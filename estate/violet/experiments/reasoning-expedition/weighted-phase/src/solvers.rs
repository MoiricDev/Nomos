use std::f64::consts::{PI, TAU};
use std::time::Instant;

use crate::Graph;

pub const ARMS: [&str; 4] = [
    "fixed_phase",
    "adaptive_phase",
    "anneal",
    "adaptive_discrete",
];

pub struct Outcome {
    pub assignment: Vec<u8>,
    pub steps: u64,
    pub score: i32,
}

impl Outcome {
    fn consider(&mut self, assignment: &[u8], score: i32) -> bool {
        if score <= self.score {
            return false;
        }
        self.assignment.copy_from_slice(assignment);
        self.score = score;
        true
    }
}

#[derive(Clone, Copy)]
struct Budget {
    deadline: Instant,
    step_cap: u64,
}

impl Budget {
    fn allows(self, completed_steps: u64) -> bool {
        completed_steps < self.step_cap && Instant::now() < self.deadline
    }
}

pub fn solve(
    graph: &Graph,
    method: usize,
    variant: usize,
    seed: u64,
    deadline: Instant,
    step_cap: u64,
) -> Outcome {
    let mut initial = Rng(seed ^ 0x9887_4652_04df_0c10);
    let assignment: Vec<u8> = (0..graph.n).map(|_| (initial.next() >> 63) as u8).collect();
    let mut best = Outcome {
        score: graph.score(&assignment),
        assignment,
        steps: 0,
    };
    let budget = Budget { deadline, step_cap };
    if graph.edges.is_empty() || !budget.allows(0) {
        return best;
    }

    let mut rng = Rng(seed ^ 0x36cb_6834_5f0e_5aa8);
    match method {
        0 | 1 => phase(graph, variant, method == 1, budget, &mut rng, &mut best),
        2 => anneal(graph, variant, budget, &mut rng, &mut best),
        3 => adaptive_discrete(graph, variant, budget, &mut rng, &mut best),
        _ => unreachable!("unknown solver arm"),
    }
    best
}

// SplitMix64 with a separate stream for the shared initial assignment.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let bits = self.0;
        let bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        bits ^ (bits >> 31)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 * (1.0 / (1_u64 << 53) as f64)
    }

    fn index(&mut self, len: usize) -> usize {
        ((u128::from(self.next()) * len as u128) >> 64) as usize
    }
}

const BASE_PENALTY: u8 = 4;
const MAX_PENALTY: u8 = 12;

struct Penalties(Vec<u8>);

impl Penalties {
    fn new(graph: &Graph) -> Self {
        Self(vec![BASE_PENALTY; graph.edges.len()])
    }

    // Each unit is a quarter of the original edge magnitude. `on_change`
    // receives the change in signed weight, still in quarter units.
    fn adjust(
        &mut self,
        graph: &Graph,
        bits: &[u8],
        mut on_change: impl FnMut(usize, usize, usize, i32),
    ) -> bool {
        let mut changed = false;
        for (edge, (&(left, right, weight), level)) in
            graph.edges.iter().zip(&mut self.0).enumerate()
        {
            let cut = bits[left] != bits[right];
            let previous = *level;
            *level = if cut == (weight > 0) {
                (previous - 1).max(BASE_PENALTY)
            } else {
                (previous + 1).min(MAX_PENALTY)
            };
            if *level != previous {
                on_change(
                    edge,
                    left,
                    right,
                    weight * (i32::from(*level) - i32::from(previous)),
                );
                changed = true;
            }
        }
        changed
    }
}

struct PhaseConfig {
    sweeps: u64,
    final_lock: f64,
}

const PHASE: [PhaseConfig; 3] = [
    PhaseConfig {
        sweeps: 48,
        final_lock: 1.0,
    },
    PhaseConfig {
        sweeps: 80,
        final_lock: 1.8,
    },
    PhaseConfig {
        sweeps: 128,
        final_lock: 2.6,
    },
];
const ROUND_EVERY: u64 = 8;
const STALE_ROUNDS: u8 = 2;

fn phase(
    graph: &Graph,
    variant: usize,
    adaptive: bool,
    budget: Budget,
    rng: &mut Rng,
    best: &mut Outcome,
) {
    let config = &PHASE[variant];
    let mut angles = vec![0.0; graph.n];
    let mut trig = vec![(0.0, 0.0); graph.n];
    let mut torque = vec![0.0; graph.n];
    let mobility: Vec<_> = graph
        .neighbors
        .iter()
        .map(|edges| 1.0 / (edges.len().max(1) as f64).sqrt())
        .collect();
    let mut weights: Vec<_> = graph
        .edges
        .iter()
        .map(|&(_, _, weight)| f64::from(weight))
        .collect();
    let mut penalties = adaptive.then(|| Penalties::new(graph));
    let mut rounding = Rounding::new(graph.n);
    let mut stale_rounds = 0;

    while budget.allows(best.steps) {
        let sweep = best.steps % config.sweeps;
        if sweep == 0 {
            let cycle = best.steps / config.sweeps;
            for (angle, &bit) in angles.iter_mut().zip(&best.assignment) {
                *angle = if fresh_restart(cycle) {
                    TAU * rng.unit()
                } else {
                    let slot = bit ^ u8::from(cycle > 0 && rng.unit() < 0.125);
                    wrap_angle(PI * f64::from(slot) + 1.3 * (rng.unit() - 0.5))
                };
            }
        }

        for (entry, &angle) in trig.iter_mut().zip(&angles) {
            *entry = angle.sin_cos();
        }
        torque.fill(0.0);
        for (&(left, right, _), &weight) in graph.edges.iter().zip(&weights) {
            let (left_sin, left_cos) = trig[left];
            let (right_sin, right_cos) = trig[right];
            let force = weight * (left_sin * right_cos - left_cos * right_sin);
            torque[left] += force;
            torque[right] -= force;
        }

        // Descent on Σ w_ij cos(θ_i − θ_j), with a ramped −cos(2θ) lock.
        // Each trig pair was computed once, and the bounded Euler step
        // handles coherent forces on high-degree vertices.
        let progress = sweep as f64 / (config.sweeps - 1) as f64;
        let lock = config.final_lock * progress * progress;
        for vertex in 0..graph.n {
            let (sin, cos) = trig[vertex];
            let force = mobility[vertex] * torque[vertex] - lock * 2.0 * sin * cos;
            angles[vertex] = wrap_angle(angles[vertex] + (0.16 * force).clamp(-0.35, 0.35));
        }

        if (sweep + 1) % ROUND_EVERY == 0 {
            let score = rounding.run(graph, &angles);
            let improved = best.consider(&rounding.bits, score);
            if let Some(penalties) = &mut penalties {
                stale_rounds = if improved { 0 } else { stale_rounds + 1 };
                if stale_rounds == STALE_ROUNDS {
                    penalties.adjust(graph, &rounding.bits, |edge, _, _, delta| {
                        weights[edge] += f64::from(delta) * 0.25;
                    });
                    stale_rounds = 0;
                }
            }
        }
        best.steps += 1;
    }
}

fn wrap_angle(angle: f64) -> f64 {
    let angle = if angle < 0.0 { angle + TAU } else { angle };
    if angle >= TAU { angle - TAU } else { angle }
}

struct Rounding {
    bits: Vec<u8>,
    crossings: Vec<(f64, usize)>,
}

impl Rounding {
    fn new(n: usize) -> Self {
        Self {
            bits: vec![0; n],
            crossings: vec![(0.0, 0); n],
        }
    }

    // Enumerate the cuts of a single rotating hyperplane over half a turn.
    // Each vertex crosses once. Evaluate tied crossings as a group so the
    // incumbent is always a genuine projection of the phase state.
    fn run(&mut self, graph: &Graph, angles: &[f64]) -> i32 {
        for (vertex, &angle) in angles.iter().enumerate() {
            let upper_half = angle < PI;
            self.bits[vertex] = u8::from(upper_half);
            self.crossings[vertex] = (if upper_half { angle } else { angle - PI }, vertex);
        }
        self.crossings
            .sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut score = graph.score(&self.bits);
        let mut best_score = score;
        let mut best_prefix = 0;
        for (index, &(angle, vertex)) in self.crossings.iter().enumerate() {
            for &(neighbor, weight) in &graph.neighbors[vertex] {
                score += flip_gain(weight, self.bits[vertex] != self.bits[neighbor]);
            }
            self.bits[vertex] ^= 1;
            let end_of_group = self
                .crossings
                .get(index + 1)
                .is_none_or(|next| next.0 != angle);
            if end_of_group && score > best_score {
                best_score = score;
                best_prefix = index + 1;
            }
        }
        for &(_, vertex) in &self.crossings[best_prefix..] {
            self.bits[vertex] ^= 1;
        }
        best_score
    }
}

fn flip_gain(weight: i32, cut: bool) -> i32 {
    if cut { -weight } else { weight }
}

struct Incremental {
    bits: Vec<u8>,
    gains: Vec<i32>,
    score: i32,
}

impl Incremental {
    fn new(graph: &Graph, bits: &[u8]) -> Self {
        let mut state = Self {
            bits: bits.to_vec(),
            gains: vec![0; graph.n],
            score: 0,
        };
        state.rebuild(graph);
        state
    }

    fn rebuild(&mut self, graph: &Graph) {
        self.score = 0;
        self.gains.fill(0);
        for &(left, right, weight) in &graph.edges {
            let cut = self.bits[left] != self.bits[right];
            let gain = flip_gain(weight, cut);
            self.gains[left] += gain;
            self.gains[right] += gain;
            if cut {
                self.score += weight;
            }
        }
    }

    fn flip(&mut self, graph: &Graph, vertex: usize) {
        self.score += self.gains[vertex];
        self.gains[vertex] = -self.gains[vertex];
        self.bits[vertex] ^= 1;
        for &(neighbor, weight) in &graph.neighbors[vertex] {
            let after = flip_gain(weight, self.bits[vertex] != self.bits[neighbor]);
            self.gains[neighbor] += 2 * after;
        }
    }
}

fn fresh_restart(cycle: u64) -> bool {
    cycle > 0 && cycle.is_multiple_of(4)
}

fn restart(bits: &mut [u8], best: &[u8], cycle: u64, probability: f64, rng: &mut Rng) {
    if fresh_restart(cycle) {
        for bit in bits {
            *bit = (rng.next() >> 63) as u8;
        }
    } else {
        for (bit, &previous) in bits.iter_mut().zip(best) {
            *bit = previous ^ u8::from(rng.unit() < probability);
        }
    }
}

fn anneal(graph: &Graph, variant: usize, budget: Budget, rng: &mut Rng, best: &mut Outcome) {
    let (cycle_sweeps, hot_scale) = [(32, 0.8), (64, 1.2), (128, 1.8)][variant];
    let max_degree = graph.neighbors.iter().map(Vec::len).max().unwrap_or(0);
    let hot = hot_scale * (max_degree as f64).sqrt();
    let cooling_rate = (0.18 / hot).powf(1.0 / (cycle_sweeps - 1) as f64);
    let mut temperature = hot;
    let mut acceptance = vec![1.0; max_degree + 1];
    let mut order: Vec<_> = (0..graph.n).collect();
    let mut accepted = Vec::with_capacity(graph.n);
    let mut state = Incremental::new(graph, &best.assignment);

    while budget.allows(best.steps) {
        if best.steps > 0 && best.steps.is_multiple_of(cycle_sweeps) {
            restart(
                &mut state.bits,
                &best.assignment,
                best.steps / cycle_sweeps,
                0.125,
                rng,
            );
            state.rebuild(graph);
            best.consider(&state.bits, state.score);
            temperature = hot;
        }

        let ratio = (-1.0 / temperature).exp();
        for loss in 1..=max_degree {
            acceptance[loss] = acceptance[loss - 1] * ratio;
        }
        for index in (1..order.len()).rev() {
            order.swap(index, rng.index(index + 1));
        }

        // Each accepted vertex flips only once per sweep. Recover the best
        // prefix at the end without copying an assignment for every gain.
        accepted.clear();
        let mut best_prefix = 0;
        let mut best_score = best.score;
        for &vertex in &order {
            let gain = state.gains[vertex];
            if gain >= 0 || rng.unit() < acceptance[gain.unsigned_abs() as usize] {
                state.flip(graph, vertex);
                accepted.push(vertex);
                if state.score > best_score {
                    best_score = state.score;
                    best_prefix = accepted.len();
                }
            }
        }
        if best_score > best.score {
            best.assignment.copy_from_slice(&state.bits);
            for &vertex in &accepted[best_prefix..] {
                best.assignment[vertex] ^= 1;
            }
            best.score = best_score;
        }
        temperature *= cooling_rate;
        best.steps += 1;
    }
}

struct AdaptiveGains {
    values: Vec<i64>,
    incident: Vec<Vec<(usize, usize)>>,
}

impl AdaptiveGains {
    fn new(graph: &Graph) -> Self {
        let mut incident: Vec<_> = graph
            .neighbors
            .iter()
            .map(|row| Vec::with_capacity(row.len()))
            .collect();
        for (edge, &(left, right, _)) in graph.edges.iter().enumerate() {
            incident[left].push((right, edge));
            incident[right].push((left, edge));
        }
        Self {
            values: vec![0; graph.n],
            incident,
        }
    }

    fn rebuild(&mut self, graph: &Graph, bits: &[u8], penalties: &Penalties) {
        self.values.fill(0);
        for (&(left, right, weight), &units) in graph.edges.iter().zip(&penalties.0) {
            let gain = i64::from(flip_gain(
                weight * i32::from(units),
                bits[left] != bits[right],
            ));
            self.values[left] += gain;
            self.values[right] += gain;
        }
    }

    fn after_flip(&mut self, graph: &Graph, bits: &[u8], penalties: &Penalties, vertex: usize) {
        self.values[vertex] = -self.values[vertex];
        for &(neighbor, edge) in &self.incident[vertex] {
            let weight = graph.edges[edge].2 * i32::from(penalties.0[edge]);
            let after = flip_gain(weight, bits[vertex] != bits[neighbor]);
            self.values[neighbor] += i64::from(2 * after);
        }
    }

    fn update(&mut self, graph: &Graph, bits: &[u8], penalties: &mut Penalties) -> bool {
        penalties.adjust(graph, bits, |_, left, right, signed_delta| {
            let gain_delta = i64::from(flip_gain(signed_delta, bits[left] != bits[right]));
            self.values[left] += gain_delta;
            self.values[right] += gain_delta;
        })
    }

    fn steepest(
        &self,
        allow_flat: bool,
        last: Option<usize>,
        rng: &mut Rng,
    ) -> Option<(usize, i64)> {
        let mut winner = None;
        let mut best_gain = 0;
        let mut ties = 0;
        for (vertex, &gain) in self.values.iter().enumerate() {
            if gain < best_gain || (gain == 0 && (!allow_flat || last == Some(vertex))) {
                continue;
            }
            if ties == 0 || gain > best_gain {
                best_gain = gain;
                ties = 1;
                winner = Some((vertex, gain));
            } else {
                ties += 1;
                if rng.index(ties) == 0 {
                    winner = Some((vertex, gain));
                }
            }
        }
        winner
    }
}

fn adaptive_discrete(
    graph: &Graph,
    variant: usize,
    budget: Budget,
    rng: &mut Rng,
    best: &mut Outcome,
) {
    let (flat_limit, updates_per_restart, perturbation) = [
        (0, 8, 0.075),
        (graph.n / 8, 16, 0.125),
        (graph.n / 4, 32, 0.20),
    ][variant];
    let mut state = Incremental::new(graph, &best.assignment);
    let mut penalties = Penalties::new(graph);
    let mut gains = AdaptiveGains::new(graph);
    gains.rebuild(graph, &state.bits, &penalties);
    let mut flat_moves = 0;
    let mut updates = 0;
    let mut cycle = 0;
    let mut last = None;

    while budget.allows(best.steps) {
        if updates == updates_per_restart {
            cycle += 1;
            restart(&mut state.bits, &best.assignment, cycle, perturbation, rng);
            state.rebuild(graph);
            gains.rebuild(graph, &state.bits, &penalties);
            best.consider(&state.bits, state.score);
            updates = 0;
            flat_moves = 0;
            last = None;
        } else if let Some((vertex, gain)) = gains.steepest(flat_moves < flat_limit, last, rng) {
            state.flip(graph, vertex);
            gains.after_flip(graph, &state.bits, &penalties, vertex);
            best.consider(&state.bits, state.score);
            flat_moves = if gain == 0 { flat_moves + 1 } else { 0 };
            last = Some(vertex);
        } else {
            updates += 1;
            if !gains.update(graph, &state.bits, &mut penalties) {
                updates = updates_per_restart;
            }
            flat_moves = 0;
            last = None;
        }
        best.steps += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn graph(n: usize, edges: &[(usize, usize, i32)]) -> Graph {
        let mut neighbors = vec![Vec::new(); n];
        for &(left, right, weight) in edges {
            neighbors[left].push((right, weight));
            neighbors[right].push((left, weight));
        }
        Graph {
            n,
            edges: edges.to_vec(),
            neighbors,
        }
    }

    #[test]
    fn exact_rounding_matches_independent_hyperplanes_with_tied_crossings() {
        let graph = graph(
            6,
            &[
                (0, 1, 1),
                (0, 2, -1),
                (1, 3, 1),
                (2, 4, -1),
                (3, 4, 1),
                (4, 5, -1),
            ],
        );
        let angles = [0.0, 0.0, PI, 0.7, 3.9, 2.6];
        let sampled_best = [0.1, 0.73, 1.3, 2.9]
            .into_iter()
            .map(|axis| {
                let bits: Vec<_> = angles
                    .iter()
                    .map(|angle| u8::from((angle - axis).sin() > 0.0))
                    .collect();
                graph.score(&bits)
            })
            .max()
            .unwrap();

        let mut rounding = Rounding::new(graph.n);
        assert_eq!(rounding.run(&graph, &angles), sampled_best);
        assert_eq!(graph.score(&rounding.bits), sampled_best);
        assert_eq!(rounding.bits[0], rounding.bits[1]);
        assert_ne!(rounding.bits[0], rounding.bits[2]);
    }

    #[test]
    fn shared_penalties_rise_and_decay_for_both_edge_signs() {
        let graph = graph(4, &[(0, 1, 1), (0, 2, -1), (2, 3, 1), (1, 3, -1)]);
        let unsatisfied = [0, 0, 1, 1];
        let satisfied = [0, 1, 0, 1];
        let mut penalties = Penalties::new(&graph);
        let mut observed = Vec::new();
        assert!(
            penalties.adjust(&graph, &unsatisfied, |_, _, _, signed_delta| observed
                .push(signed_delta))
        );
        assert_eq!(observed, [1, -1, 1, -1]);
        for _ in 0..16 {
            penalties.adjust(&graph, &unsatisfied, |_, _, _, _| {});
        }
        assert_eq!(penalties.0, [MAX_PENALTY; 4]);
        assert!(!penalties.adjust(&graph, &unsatisfied, |_, _, _, _| unreachable!()));
        for _ in 0..16 {
            penalties.adjust(&graph, &satisfied, |_, _, _, _| {});
        }
        assert_eq!(penalties.0, [BASE_PENALTY; 4]);
        assert!(!penalties.adjust(&graph, &satisfied, |_, _, _, _| unreachable!()));
    }

    #[test]
    fn flip_gains_match_independent_rescoring_after_flips_and_reweights() {
        let graph = graph(
            5,
            &[(0, 1, 1), (1, 2, -1), (2, 3, 1), (0, 3, -1), (0, 2, 1)],
        );
        let mut state = Incremental::new(&graph, &[1, 0, 0, 1, 0]);
        let mut penalties = Penalties::new(&graph);
        let mut gains = AdaptiveGains::new(&graph);
        gains.rebuild(&graph, &state.bits, &penalties);

        for vertex in [3, 0, 1, 2, 4, 0, 3, 2] {
            state.flip(&graph, vertex);
            gains.after_flip(&graph, &state.bits, &penalties, vertex);
            gains.update(&graph, &state.bits, &mut penalties);
            assert_eq!(state.score, graph.score(&state.bits));
            let surrogate = |bits: &[u8]| -> i64 {
                graph
                    .edges
                    .iter()
                    .zip(&penalties.0)
                    .filter(|&(&(left, right, _), _)| bits[left] != bits[right])
                    .map(|(&(_, _, weight), &units)| i64::from(weight) * i64::from(units))
                    .sum()
            };
            let current = surrogate(&state.bits);
            for vertex in 0..graph.n {
                let mut flipped = state.bits.clone();
                flipped[vertex] ^= 1;
                assert_eq!(state.gains[vertex], graph.score(&flipped) - state.score);
                assert_eq!(gains.values[vertex], surrogate(&flipped) - current);
            }
        }
    }

    #[test]
    fn paired_initialization_and_best_witness_replay_in_every_arm_and_variant() {
        let graph = graph(
            6,
            &[
                (0, 1, 1),
                (1, 2, -1),
                (2, 3, 1),
                (0, 3, -1),
                (0, 2, 1),
                (3, 4, 1),
                (4, 5, -1),
            ],
        );
        let future = Instant::now() + Duration::from_secs(30);
        let initial = solve(&graph, 0, 0, 5, future, 0);
        for method in 0..ARMS.len() {
            for variant in 0..3 {
                let expired = solve(&graph, method, variant, 5, Instant::now(), 256);
                let no_steps = solve(&graph, method, variant, 5, future, 0);
                assert_eq!(expired.steps, 0);
                assert_eq!(no_steps.steps, 0);
                assert_eq!(expired.assignment, initial.assignment);
                assert_eq!(no_steps.assignment, initial.assignment);

                let prefix = solve(&graph, method, variant, 5, future, 17);
                let result = solve(&graph, method, variant, 5, future, 256);
                let replay = solve(&graph, method, variant, 5, future, result.steps);
                assert_eq!(prefix.steps, 17);
                assert_eq!(result.steps, 256);
                assert_eq!(replay.steps, result.steps);
                assert_eq!(replay.assignment, result.assignment);
                assert_eq!(replay.score, result.score);
                assert_eq!(result.score, graph.score(&result.assignment));
                assert!(result.score >= prefix.score && prefix.score >= initial.score);
                assert_eq!(result.score, 4);
            }
        }
    }
}
