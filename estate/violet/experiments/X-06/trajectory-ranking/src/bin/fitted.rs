use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::io::{self, Read, Write};

const OBSERVATIONS: usize = 4;
const ACTIONS: usize = 3;
const EDGE_CONTEXTS: usize = ACTIONS * OBSERVATIONS;
const EDGE_COUNT: usize = EDGE_CONTEXTS * OBSERVATIONS;
const MAX_TRAIN_ACTIONS: usize = 4;
const MAX_PROBE_ACTIONS: usize = 2;
const MAX_FUTURE_ACTIONS: usize = 3;
const MAX_HISTORY: usize = MAX_TRAIN_ACTIONS - 1;
const MAX_INPUT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TRAIN_ROWS: usize = 4096;
const MAX_PROBE_ROWS: usize = 96;
const MAX_QUERIES: usize = 100_000;
const MAX_OPTIONS: usize = 27;

const EDGE_PRIOR: f64 = 1.0;
const HISTORY_PRIORS: [f64; 4] = [0.5, 2.0, 8.0, 32.0];
const PROBE_COUNT_WEIGHT: f64 = 4.0;
const STATE_COUNTS: [usize; 4] = [2, 4, 6, 8];
const MAX_STATES: usize = 8;
const SEEDS: [u64; 3] = [
    0x6a09_e667_f3bc_c909,
    0xbb67_ae85_84ca_a73b,
    0x3c6e_f372_fe94_f82b,
];
const SELECTION_STEPS: usize = 64;
const REFIT_STEPS: usize = 32;
const PROBE_STEPS: usize = 12;
const FIT_RESET_PRIOR: f64 = 0.5;
const FIT_TRANSITION_PRIOR: f64 = 0.75;
const PROBE_RESET_PRIOR: f64 = 16.0;
const PROBE_TRANSITION_PRIOR: f64 = 16.0;
const VALIDATION_TAIL: usize = 2;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
enum Action {
    Raise,
    Reverse,
    Take,
}

#[derive(Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
struct Trace {
    actions: Vec<Action>,
    observations: Vec<usize>,
}

#[derive(Deserialize)]
struct PathOption {
    id: String,
    #[serde(flatten)]
    trace: Trace,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    id: String,
    prefix: Trace,
    options: Vec<PathOption>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    training: Vec<Trace>,
    probes: Vec<Trace>,
    queries: Vec<Query>,
}

#[derive(Serialize)]
struct Row<'a> {
    id: &'a str,
    edge: Option<&'a str>,
    n_gram: Option<&'a str>,
    hidden_markov: Option<&'a str>,
}

#[derive(Serialize)]
struct Output<'a> {
    rows: Vec<Row<'a>>,
    metadata: Value,
}

fn require(condition: bool, message: &'static str) -> io::Result<()> {
    if condition {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidData, message))
    }
}

impl Trace {
    fn validate(&self, max_actions: usize) -> io::Result<()> {
        require(
            self.actions.len() <= max_actions
                && self.observations.len() == self.actions.len() + 1
                && self.observations.iter().all(|&value| value < OBSERVATIONS),
            "trace has invalid action length or observations",
        )
    }

    fn action_word(&self) -> usize {
        self.actions
            .iter()
            .fold(0, |word, action| word * ACTIONS + *action as usize)
    }
}

impl Input {
    fn validate(&self) -> io::Result<()> {
        require(
            self.training.len() <= MAX_TRAIN_ROWS
                && self.training.iter().any(|trace| !trace.actions.is_empty())
                && self.probes.len() <= MAX_PROBE_ROWS
                && self.queries.len() <= MAX_QUERIES,
            "input trace or query count outside fitted limits",
        )?;
        for trace in &self.training {
            trace.validate(MAX_TRAIN_ACTIONS)?;
        }
        for trace in &self.probes {
            trace.validate(MAX_PROBE_ACTIONS)?;
        }
        for query in &self.queries {
            query.prefix.validate(MAX_TRAIN_ACTIONS)?;
            require(
                query.options.len() <= MAX_OPTIONS,
                "too many options in query",
            )?;
            if let Some(first) = query.options.first() {
                let endpoint = query.prefix.observations[query.prefix.actions.len()];
                for option in &query.options {
                    option.trace.validate(MAX_FUTURE_ACTIONS)?;
                    require(
                        option.trace.observations[0] == endpoint
                            && option.trace.actions == first.trace.actions,
                        "options must start at the prefix endpoint and share an action word",
                    )?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct WeightedTrace<'a> {
    trace: &'a Trace,
    weight: f64,
}

fn compress(traces: &[Trace]) -> Vec<WeightedTrace<'_>> {
    let mut counts = BTreeMap::new();
    for trace in traces {
        *counts.entry(trace).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(trace, count)| WeightedTrace {
            trace,
            weight: f64::from(count),
        })
        .collect()
}

fn edge_context(action: Action, from: usize) -> usize {
    action as usize * OBSERVATIONS + from
}

fn edge_index(action: Action, from: usize, to: usize) -> usize {
    edge_context(action, from) * OBSERVATIONS + to
}

// The next edge is conditioned on current observation and the most recent
// (action, preceding observation) pairs. Its current observation determines
// the endpoint of the previous edge, so storing both endpoints is redundant.
#[derive(Clone, Copy, Default)]
struct History {
    recent: [usize; MAX_HISTORY],
    len: usize,
}

impl History {
    fn push(&mut self, action: Action, from: usize) {
        self.recent.rotate_right(1);
        self.recent[0] = edge_context(action, from);
        self.len = (self.len + 1).min(MAX_HISTORY);
    }

    fn contexts(&self, context: usize, depth: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        std::iter::once(context)
            .chain(
                self.recent[..self.len.min(depth)]
                    .iter()
                    .scan(context, |key, &edge| {
                        *key = *key * EDGE_CONTEXTS + edge;
                        Some(*key)
                    }),
            )
            .enumerate()
    }

    fn from_trace(trace: &Trace) -> Self {
        let mut history = Self::default();
        for (&action, &from) in trace.actions.iter().zip(&trace.observations) {
            history.push(action, from);
        }
        history
    }
}

#[derive(Clone, Copy)]
struct HistoryFit {
    depth: usize,
    prior: f64,
}

struct Marginals {
    counts: [HashMap<usize, [f64; OBSERVATIONS]>; MAX_HISTORY + 1],
}

impl Marginals {
    fn fit(rows: &[WeightedTrace<'_>]) -> Self {
        let mut model = Self {
            counts: Default::default(),
        };
        model.add(rows, 1.0);
        model
    }

    fn add(&mut self, rows: &[WeightedTrace<'_>], multiplier: f64) {
        for &WeightedTrace { trace, weight } in rows {
            let mut history = History::default();
            for (&action, levels) in trace.actions.iter().zip(trace.observations.windows(2)) {
                let (from, to) = (levels[0], levels[1]);
                for (depth, context) in history.contexts(edge_context(action, from), MAX_HISTORY) {
                    self.counts[depth].entry(context).or_default()[to] += weight * multiplier;
                }
                history.push(action, from);
            }
        }
    }

    fn probability(
        &self,
        history: History,
        context: usize,
        to: usize,
        fit: HistoryFit,
    ) -> (f64, f64) {
        let edge = self.backoff(0, context, to, EDGE_PRIOR, 1.0 / OBSERVATIONS as f64);
        let mut probability = edge;
        for (depth, key) in history.contexts(context, fit.depth).skip(1) {
            probability = self.backoff(depth, key, to, fit.prior, probability);
        }
        (edge, probability)
    }

    fn backoff(&self, depth: usize, key: usize, to: usize, prior: f64, parent: f64) -> f64 {
        match self.counts[depth].get(&key) {
            Some(counts) => (counts[to] + prior * parent) / (counts.iter().sum::<f64>() + prior),
            None => parent,
        }
    }

    fn score(&self, mut history: History, trace: &Trace, fit: HistoryFit, tail: usize) -> [f64; 2] {
        let mut log_scores = [0.0, 0.0];
        let start = trace.actions.len().saturating_sub(tail);
        for (index, (&action, levels)) in trace
            .actions
            .iter()
            .zip(trace.observations.windows(2))
            .enumerate()
        {
            let (from, to) = (levels[0], levels[1]);
            if index >= start {
                let (edge, history) =
                    self.probability(history, edge_context(action, from), to, fit);
                log_scores[0] += edge.ln();
                log_scores[1] += history.ln();
            }
            history.push(action, from);
        }
        log_scores
    }
}

fn select_history(marginals: &Marginals, validation: &[WeightedTrace<'_>]) -> (HistoryFit, f64) {
    let mut best = (
        HistoryFit {
            depth: 0,
            prior: EDGE_PRIOR,
        },
        f64::NEG_INFINITY,
    );
    for depth in 1..=MAX_HISTORY {
        for prior in HISTORY_PRIORS {
            let fit = HistoryFit { depth, prior };
            let score = validation
                .iter()
                .map(|row| {
                    row.weight
                        * marginals.score(History::default(), row.trace, fit, VALIDATION_TAIL)[1]
                })
                .sum::<f64>();
            if score > best.1 {
                best = (fit, score);
            }
        }
    }
    best
}

type Belief = [f64; MAX_STATES];
type Kernel = [Belief; MAX_STATES];

#[derive(Clone)]
struct Hmm {
    states: usize,
    reset: [Belief; OBSERVATIONS],
    transitions: [Kernel; EDGE_COUNT],
}

fn normalize(distribution: &mut [f64]) -> f64 {
    let scale = distribution.iter().sum::<f64>();
    for probability in distribution {
        *probability /= scale;
    }
    scale
}

impl Hmm {
    fn prior(states: usize, marginals: &Marginals) -> Self {
        let mut model = Self {
            states,
            reset: [[0.0; MAX_STATES]; OBSERVATIONS],
            transitions: [[[0.0; MAX_STATES]; MAX_STATES]; EDGE_COUNT],
        };
        for initial in &mut model.reset {
            initial[..states].fill(FIT_RESET_PRIOR / states as f64);
        }
        for (edge, kernel) in model.transitions.iter_mut().enumerate() {
            let context = edge / OBSERVATIONS;
            let to = edge % OBSERVATIONS;
            let probability =
                marginals.backoff(0, context, to, EDGE_PRIOR, 1.0 / OBSERVATIONS as f64);
            for row in &mut kernel[..states] {
                row[..states].fill(FIT_TRANSITION_PRIOR * probability / states as f64);
            }
        }
        model
    }

    fn perturb(&mut self, seed: u64) {
        let mut rng = SplitMix64(seed);
        for initial in &mut self.reset {
            for weight in &mut initial[..self.states] {
                *weight *= rng.weight();
            }
        }
        for kernel in &mut self.transitions {
            for row in &mut kernel[..self.states] {
                for weight in &mut row[..self.states] {
                    *weight *= rng.weight();
                }
            }
        }
        self.normalize();
    }

    fn anchored_prior(&self) -> Self {
        let mut prior = self.clone();
        for initial in &mut prior.reset {
            for value in &mut initial[..self.states] {
                *value *= PROBE_RESET_PRIOR;
            }
        }
        for kernel in &mut prior.transitions {
            for row in &mut kernel[..self.states] {
                for value in &mut row[..self.states] {
                    *value *= PROBE_TRANSITION_PRIOR;
                }
            }
        }
        prior
    }

    fn normalize(&mut self) {
        for initial in &mut self.reset {
            normalize(&mut initial[..self.states]);
        }
        for kernels in self.transitions.chunks_exact_mut(OBSERVATIONS) {
            for state in 0..self.states {
                let scale = kernels
                    .iter()
                    .map(|kernel| kernel[state][..self.states].iter().sum::<f64>())
                    .sum::<f64>();
                for kernel in kernels.iter_mut() {
                    for value in &mut kernel[state][..self.states] {
                        *value /= scale;
                    }
                }
            }
        }
    }

    // For the observed edge, sum the joint transition over the previous
    // latent state. The normalization constant is its conditional likelihood.
    fn filter(&self, belief: &Belief, edge: usize) -> (Belief, f64) {
        let mut next = [0.0; MAX_STATES];
        for (&weight, row) in belief[..self.states].iter().zip(&self.transitions[edge]) {
            for (destination, &probability) in next[..self.states].iter_mut().zip(row) {
                *destination += weight * probability;
            }
        }
        let scale = normalize(&mut next[..self.states]);
        (next, scale)
    }

    fn score(&self, mut belief: Belief, trace: &Trace, tail: usize) -> (Belief, f64) {
        let mut log_score = 0.0;
        let start = trace.actions.len().saturating_sub(tail);
        for (index, (&action, levels)) in trace
            .actions
            .iter()
            .zip(trace.observations.windows(2))
            .enumerate()
        {
            let (next, likelihood) = self.filter(&belief, edge_index(action, levels[0], levels[1]));
            belief = next;
            if index >= start {
                log_score += likelihood.ln();
            }
        }
        (belief, log_score)
    }

    fn add_expected_counts(&self, counts: &mut Self, trace: &Trace, weight: f64) {
        let mut edges = [0; MAX_TRAIN_ACTIONS];
        let mut scales = [0.0; MAX_TRAIN_ACTIONS];
        let mut forward = [[0.0; MAX_STATES]; MAX_TRAIN_ACTIONS];
        let initial = trace.observations[0];
        let mut belief = self.reset[initial];
        for (index, (&action, levels)) in trace
            .actions
            .iter()
            .zip(trace.observations.windows(2))
            .enumerate()
        {
            edges[index] = edge_index(action, levels[0], levels[1]);
            forward[index] = belief;
            (belief, scales[index]) = self.filter(&belief, edges[index]);
        }

        let mut backward = [1.0; MAX_STATES];
        for index in (0..trace.actions.len()).rev() {
            let kernel = &self.transitions[edges[index]];
            let kernel_counts = &mut counts.transitions[edges[index]];
            for likelihood in &mut backward[..self.states] {
                *likelihood /= scales[index];
            }
            let mut previous = [0.0; MAX_STATES];
            for state in 0..self.states {
                let left_mass = weight * forward[index][state];
                for (next, &right_mass) in backward[..self.states].iter().enumerate() {
                    let continuation = kernel[state][next] * right_mass;
                    previous[state] += continuation;
                    kernel_counts[state][next] += left_mass * continuation;
                }
            }
            backward = previous;
        }
        for (state, &likelihood) in backward[..self.states].iter().enumerate() {
            counts.reset[initial][state] += weight * self.reset[initial][state] * likelihood;
        }
    }

    fn fit(mut self, prior: &Self, rows: &[WeightedTrace<'_>], steps: usize) -> Self {
        for _ in 0..steps {
            let mut counts = prior.clone();
            for &WeightedTrace { trace, weight } in rows {
                self.add_expected_counts(&mut counts, trace, weight);
            }
            counts.normalize();
            self = counts;
        }
        self
    }
}

// Use a fixed stream for reproducible, asymmetric initializations.
struct SplitMix64(u64);

impl SplitMix64 {
    fn weight(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^= mixed >> 31;
        let uniform = (mixed >> 11) as f64 * (1.0 / (1u64 << 53) as f64);
        0.001 + uniform.powi(4)
    }
}

struct HmmFit {
    model: Hmm,
    seed: u64,
    score: f64,
}

fn select_hmm(
    marginals: &Marginals,
    fitting: &[WeightedTrace<'_>],
    validation: &[WeightedTrace<'_>],
) -> HmmFit {
    let mut best: Option<HmmFit> = None;
    for states in STATE_COUNTS {
        let prior = Hmm::prior(states, marginals);
        for seed in SEEDS {
            let mut model = prior.clone();
            model.perturb(seed);
            let model = model.fit(&prior, fitting, SELECTION_STEPS);
            let score = validation
                .iter()
                .map(|row| {
                    let initial = model.reset[row.trace.observations[0]];
                    row.weight * model.score(initial, row.trace, VALIDATION_TAIL).1
                })
                .sum::<f64>();
            if best.as_ref().is_none_or(|best| score > best.score) {
                best = Some(HmmFit { model, seed, score });
            }
        }
    }
    best.expect("at least one HMM configuration")
}

fn rank<'a>(
    query: &'a Query,
    marginals: &Marginals,
    history_fit: HistoryFit,
    hmm: &Hmm,
) -> Row<'a> {
    let history = History::from_trace(&query.prefix);
    let initial = hmm.reset[query.prefix.observations[0]];
    let belief = hmm.score(initial, &query.prefix, 0).0;
    let mut best = [(f64::NEG_INFINITY, None); 3];
    for option in &query.options {
        let (future, tail) = (&option.trace, option.trace.actions.len());
        let [edge, n_gram] = marginals.score(history, future, history_fit, tail);
        let hidden_markov = hmm.score(belief, future, tail).1;
        for (winner, score) in best.iter_mut().zip([edge, n_gram, hidden_markov]) {
            if score > winner.0 {
                *winner = (score, Some(option.id.as_str()));
            }
        }
    }
    Row {
        id: &query.id,
        edge: best[0].1,
        n_gram: best[1].1,
        hidden_markov: best[2].1,
    }
}

fn run(input: &Input) -> Output<'_> {
    let training = compress(&input.training);
    let probes = compress(&input.probes);
    let longest = training
        .iter()
        .map(|row| row.trace.actions.len())
        .max()
        .unwrap_or(0);
    let (validation, fitting): (Vec<_>, Vec<_>) = training
        .iter()
        .copied()
        .partition(|row| row.trace.actions.len() == longest && row.trace.action_word() % 5 == 1);
    let use_holdout =
        !validation.is_empty() && fitting.iter().any(|row| !row.trace.actions.is_empty());
    let (fitting, validation) = if use_holdout {
        (fitting.as_slice(), validation.as_slice())
    } else {
        (training.as_slice(), training.as_slice())
    };
    let validation_steps = validation
        .iter()
        .map(|row| row.weight * row.trace.actions.len().min(VALIDATION_TAIL) as f64)
        .sum::<f64>();
    let selection_marginals = Marginals::fit(fitting);
    let (history_fit, history_validation_score) = select_history(&selection_marginals, validation);
    let HmmFit {
        model,
        seed,
        score: hmm_validation_score,
    } = select_hmm(&selection_marginals, fitting, validation);
    let states = model.states;

    let mut marginals = Marginals::fit(&training);
    let full_prior = Hmm::prior(states, &marginals);
    let mut hmm = model.fit(&full_prior, &training, REFIT_STEPS);
    marginals.add(&probes, PROBE_COUNT_WEIGHT);
    if !probes.is_empty() {
        let anchor = hmm.anchored_prior();
        hmm = hmm.fit(&anchor, &probes, PROBE_STEPS);
    }

    let rows = input
        .queries
        .iter()
        .map(|query| rank(query, &marginals, history_fit, &hmm))
        .collect();
    Output {
        rows,
        metadata: json!({
            "training_rows": input.training.len(),
            "probe_rows": input.probes.len(),
            "selection": {
                "rule": if use_holdout { "held_out_longest_action_words" } else { "pooled_training_fallback" },
                "validation_tail": VALIDATION_TAIL,
                "validation_scored_transitions": validation_steps,
            },
            "edge": {
                "prior_strength": EDGE_PRIOR,
                "probe_count_weight": PROBE_COUNT_WEIGHT,
            },
            "n_gram": {
                "previous_edges": history_fit.depth,
                "backoff_prior_strength": history_fit.prior,
                "mean_validation_log_likelihood": history_validation_score / validation_steps,
                "probe_count_weight": PROBE_COUNT_WEIGHT,
            },
            "hidden_markov": {
                "latent_states_per_observation": states,
                "state_counts": STATE_COUNTS,
                "starts_per_state_count": SEEDS.len(),
                "selected_seed": format!("{seed:016x}"),
                "mean_validation_log_likelihood": hmm_validation_score / validation_steps,
                "selection_steps": SELECTION_STEPS,
                "refit_steps": REFIT_STEPS,
                "probe_steps": if probes.is_empty() { 0 } else { PROBE_STEPS },
                "probe_reset_prior_strength": PROBE_RESET_PRIOR,
                "probe_transition_prior_strength": PROBE_TRANSITION_PRIOR,
            },
        }),
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    require(
        bytes.len() as u64 <= MAX_INPUT_BYTES,
        "fitted input exceeds byte limit",
    )?;
    let input: Input = serde_json::from_slice(&bytes)?;
    input.validate()?;
    let output = run(&input);
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut stdout, &output)?;
    writeln!(stdout)?;
    stdout.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-12,
            "{actual} versus {expected}"
        );
    }

    #[test]
    fn scaled_filter_and_expected_counts_match_latent_path_enumeration() {
        let trace = Trace {
            actions: vec![Action::Take, Action::Reverse],
            observations: vec![2, 1, 1],
        };
        let states = 2;
        let first_edge = edge_index(Action::Take, 2, 1);
        let second_edge = edge_index(Action::Reverse, 1, 1);
        let prior = Hmm::prior(states, &Marginals::fit(&[]));
        let mut model = prior.clone();
        model.perturb(SEEDS[0]);
        let mut probability = 0.0;
        let mut reset_mass = [0.0; MAX_STATES];
        let mut first_mass = [[0.0; MAX_STATES]; MAX_STATES];
        let mut second_mass = [[0.0; MAX_STATES]; MAX_STATES];
        for start in 0..states {
            for middle in 0..states {
                for end in 0..states {
                    let mass = model.reset[2][start]
                        * model.transitions[first_edge][start][middle]
                        * model.transitions[second_edge][middle][end];
                    probability += mass;
                    reset_mass[start] += mass;
                    first_mass[start][middle] += mass;
                    second_mass[middle][end] += mass;
                }
            }
        }
        close(model.score(model.reset[2], &trace, 2).1.exp(), probability);

        let weight = 3.0;
        let mut counts = prior.clone();
        model.add_expected_counts(&mut counts, &trace, weight);
        for state in 0..states {
            close(
                counts.reset[2][state] - prior.reset[2][state],
                weight * reset_mass[state] / probability,
            );
            for next in 0..states {
                for (edge, mass) in [
                    (first_edge, first_mass[state][next]),
                    (second_edge, second_mass[state][next]),
                ] {
                    close(
                        counts.transitions[edge][state][next]
                            - prior.transitions[edge][state][next],
                        weight * mass / probability,
                    );
                }
            }
        }
    }
}
