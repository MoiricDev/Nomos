use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};
use std::time::Instant;

const SEEDS: [u64; 3] = [11, 23, 47];
const CALLS: [usize; 3] = [1, 2, 4];
const SITES: usize = 4;
const MASK: usize = 4;
const FEATURES: usize = 47;
const WIDTH: usize = 40;
const OUTPUT: usize = 10;
const ACTIVE: usize = WIDTH * (FEATURES + 1) + OUTPUT * (WIDTH + 1);
const BATCH: usize = 32;
const EPOCHS: usize = 44;
const RANGES: [(usize, usize); SITES] = [(0, 4), (4, 6), (6, 8), (8, 10)];
type Slots = [usize; SITES];
type Params = [i32; 9];
type Probes = [[i32; 3]; 6];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Train {
    id: String,
    p: Params,
    probes: Probes,
    slots: Slots,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    id: String,
    p: Params,
    probes: Probes,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Objective {
    Denoise,
    Mask,
    Prefix,
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        ((self.next() >> 11) as f64) / 9_007_199_254_740_992.0
    }

    fn below(&mut self, n: usize) -> usize {
        let bucket = u64::MAX / n as u64;
        loop {
            let value = self.next() / bucket;
            if value < n as u64 {
                return value as usize;
            }
        }
    }
}

fn score_features(p: Params, probes: Probes, slots: Slots) -> [f64; FEATURES] {
    let mut features = [0.0; FEATURES];
    for (out, value) in features[..9].iter_mut().zip(p) {
        *out = f64::from(value) / 6.0;
    }
    for (out, [x, y, answer]) in features[9..27]
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(probes)
    {
        out[0] = f64::from(x) / 4.0;
        out[1] = f64::from(y) / 4.0;
        out[2] = f64::from(answer) / 128.0;
    }
    for (out, slot) in features[27..].as_chunks_mut::<5>().0.iter_mut().zip(slots) {
        out[slot] = 1.0;
    }
    features
}

fn layer<const N: usize, const M: usize>(weights: &[f64], input: &[f64; N]) -> [f64; M] {
    std::array::from_fn(|i| {
        let row = &weights[i * (N + 1)..][..N + 1];
        row[..N]
            .iter()
            .zip(input)
            .fold(row[N], |sum, (weight, value)| sum + weight * value)
    })
}

fn back<const N: usize, const M: usize>(
    weights: &[f64],
    input: &[f64; N],
    upstream: [f64; M],
    gradient: &mut [f64],
) -> [f64; N] {
    let mut result = [0.0; N];
    for (i, unit) in upstream.into_iter().enumerate() {
        let index = i * (N + 1);
        gradient[index + N] += unit;
        for j in 0..N {
            gradient[index + j] += unit * input[j];
            result[j] += unit * weights[index + j];
        }
    }
    result
}

const HEAD: usize = WIDTH * (FEATURES + 1);

fn forward(weights: &[f64], x: &[f64; FEATURES]) -> ([f64; WIDTH], [f64; OUTPUT]) {
    let hidden = layer(&weights[..HEAD], x).map(f64::tanh);
    let logits = layer(&weights[HEAD..], &hidden);
    (hidden, logits)
}

fn probabilities(logits: &[f64]) -> [f64; SITES] {
    let largest = logits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut terms = [0.0; SITES];
    for (out, value) in terms.iter_mut().zip(logits) {
        *out = (value - largest).exp();
    }
    let sum: f64 = terms.iter().sum();
    terms.map(|v| v / sum)
}

fn corrupted(target: Slots, rng: &mut Rng, objective: Objective) -> (Slots, usize) {
    let time = rng.below(4) + 1;
    let marks = [(); SITES].map(|_| rng.below(4) < time);
    let masked = marks.iter().filter(|&&value| value).count();
    let working = if objective == Objective::Prefix {
        std::array::from_fn(|i| if i >= SITES - masked { MASK } else { target[i] })
    } else {
        std::array::from_fn(|i| if marks[i] { MASK } else { target[i] })
    };
    (working, time)
}

fn train_grad(row: &Train, working: Slots, weight: f64, network: &[f64], gradient: &mut [f64]) {
    let feature = score_features(row.p, row.probes, working);
    let (hidden, logits) = forward(network, &feature);
    let mut upstream = [0.0; OUTPUT];
    for (i, (lo, hi)) in RANGES.into_iter().enumerate() {
        if working[i] == MASK {
            let probs = probabilities(&logits[lo..hi]);
            for (g, prob) in upstream[lo..hi].iter_mut().zip(probs) {
                *g = prob * weight;
            }
            upstream[lo + row.slots[i]] -= weight;
        }
    }
    let middle = back(&network[HEAD..], &hidden, upstream, &mut gradient[HEAD..]);
    let middle: [f64; WIDTH] = std::array::from_fn(|i| middle[i] * (1.0 - hidden[i] * hidden[i]));
    back(&network[..HEAD], &feature, middle, &mut gradient[..HEAD]);
}

#[derive(Serialize, Deserialize)]
struct Fit {
    seed: u64,
    objective: Objective,
    network: Vec<f64>,
    updates: i32,
    fitted_rows: usize,
}

fn train(rows: &[Train], seed: u64, objective: Objective) -> Fit {
    let mut rng = Rng(seed);
    let mut weights: Vec<_> = (0..ACTIVE).map(|_| (rng.unit() - 0.5) * 0.28).collect();
    let mut m = vec![0.0; ACTIVE];
    let mut v = vec![0.0; ACTIVE];
    let mut order: Vec<_> = (0..rows.len()).collect();
    let mut updates = 0;
    for _ in 0..EPOCHS {
        for i in (1..order.len()).rev() {
            let draw = rng.below(i + 1);
            order.swap(i, draw);
        }
        for batch in order.chunks(BATCH) {
            let mut gradient = vec![0.0; ACTIVE];
            for &i in batch {
                let row = &rows[i];
                let (working, time) = corrupted(row.slots, &mut rng, objective);
                let scale = if objective == Objective::Denoise {
                    4.0 / time as f64
                } else {
                    1.0
                };
                train_grad(
                    row,
                    working,
                    scale / (4 * batch.len()) as f64,
                    &weights,
                    &mut gradient,
                );
            }
            updates += 1;
            let bias_m = 1.0 - 0.9_f64.powi(updates);
            let bias_v = 1.0 - 0.999_f64.powi(updates);
            for k in 0..ACTIVE {
                m[k] = 0.9 * m[k] + 0.1 * gradient[k];
                v[k] = 0.999 * v[k] + 0.001 * gradient[k] * gradient[k];
                weights[k] -= 0.003 * (m[k] / bias_m) / ((v[k] / bias_v).sqrt() + 1e-8);
            }
        }
    }
    assert!(weights.iter().all(|v| v.is_finite()));
    Fit {
        seed,
        objective,
        network: weights,
        updates,
        fitted_rows: rows.len() * EPOCHS,
    }
}

#[derive(Serialize, Deserialize)]
struct Prior {
    predicates: [u64; 4],
    signs: [[[u64; 2]; 2]; 3],
}

const SIGN_FIELDS: [usize; 3] = [4, 5, 6];

impl Prior {
    fn learn(rows: &[Train]) -> Self {
        let mut prior = Self {
            predicates: [1; 4],
            signs: [[[1; 2]; 2]; 3],
        };
        for row in rows {
            prior.predicates[row.slots[0]] += 1;
            for (j, field) in SIGN_FIELDS.into_iter().enumerate() {
                prior.signs[j][usize::from(row.p[field] < 0)][row.slots[j + 1]] += 1;
            }
        }
        prior
    }

    fn size(&self, p: Params, slots: Slots) -> u64 {
        SIGN_FIELDS
            .into_iter()
            .enumerate()
            .fold(self.predicates[slots[0]], |count, (j, idx)| {
                count * self.signs[j][usize::from(p[idx] < 0)][slots[j + 1]]
            })
    }
}

fn signed(sign: usize, x: i32, y: i32) -> i32 {
    if sign == 0 { x + y } else { x - y }
}

fn behavior([a, b, c, m, n, k, l, d, e]: Params, slots: Slots, x: i32, y: i32) -> i32 {
    let guard = a * x + b * y - c;
    let base = signed(slots[1], m * x, n * y);
    let left = match slots[0] {
        0 => guard >= 0,
        1 => guard > 0,
        2 => guard <= 0,
        3 => guard < 0,
        _ => unreachable!(),
    };
    if left {
        signed(slots[2], base, k * x * y + d)
    } else {
        signed(slots[3], base, l * x * y + e)
    }
}

fn exact_choices(query: &Query, prior: &Prior) -> Slots {
    let rank = |slots: Slots| {
        let discrepancy: i32 = query
            .probes
            .iter()
            .map(|&[x, y, expected]| (behavior(query.p, slots, x, y) - expected).abs())
            .sum();
        (discrepancy, std::cmp::Reverse(prior.size(query.p, slots)))
    };
    (0..32)
        .map(|i| [i >> 3, (i >> 2) & 1, (i >> 1) & 1, i & 1])
        .min_by_key(|&slots| rank(slots))
        .expect("nonempty grammar")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Schedule {
    Reverse,
    Confidence,
    Blocks,
}

fn choose_max(probs: &[f64]) -> (usize, f64) {
    let mut best = (0, probs[0]);
    for (index, &probability) in probs.iter().enumerate().skip(1) {
        if probability > best.1 {
            best = (index, probability);
        }
    }
    best
}

fn decode(query: &Query, fit: &Fit, schedule: Schedule, calls: usize) -> Slots {
    let times: &[usize] = match calls {
        1 => &[4, 0],
        2 => &[4, 2, 0],
        4 => &[4, 3, 2, 1, 0],
        _ => unreachable!(),
    };
    let nonce = query.id.as_bytes().iter().fold(fit.seed, |state, &byte| {
        (state ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    let mut rng = Rng(nonce);
    let mut working = [MASK; SITES];
    for transition in times.windows(2) {
        let time = transition[0];
        let advance = time - transition[1];
        let inputs = score_features(query.p, query.probes, working);
        let (_, logits) = forward(&fit.network, &inputs);
        let head = RANGES.map(|(lo, hi)| choose_max(&probabilities(&logits[lo..hi])[..hi - lo]));
        let active: Vec<_> = (0..SITES).filter(|&i| working[i] == MASK).collect();
        let picked: Vec<_> = match schedule {
            Schedule::Blocks => active.iter().copied().take(advance).collect(),
            Schedule::Reverse | Schedule::Confidence => {
                let draws: Vec<_> = active
                    .iter()
                    .copied()
                    .filter(|_| rng.below(time) < advance)
                    .collect();
                if schedule == Schedule::Reverse {
                    draws
                } else {
                    let mut ordered = active;
                    ordered.sort_by(|a, b| head[*b].1.total_cmp(&head[*a].1).then(a.cmp(b)));
                    ordered.truncate(draws.len());
                    ordered
                }
            }
        };
        for i in picked {
            working[i] = head[i].0;
        }
    }
    assert!(working[0] < 4 && working[1..].iter().all(|&slot| slot < 2));
    working
}

#[derive(Serialize, Deserialize)]
struct Models {
    fits: Vec<Fit>,
    prior: Prior,
}

#[derive(Serialize)]
struct Prediction<'a> {
    split: &'a str,
    id: &'a str,
    arm: &'a str,
    seed: u64,
    passes: usize,
    slots: Slots,
    model_calls: usize,
    public_evals: usize,
}

#[derive(Serialize)]
struct Timing<'a> {
    id: &'a str,
    arm: &'a str,
    seed: u64,
    passes: usize,
    elapsed_ns: u128,
}

fn emit(
    output: &mut impl Write,
    clock: &mut impl Write,
    row: Prediction<'_>,
    elapsed_ns: u128,
) -> Result<(), Box<dyn std::error::Error>> {
    serde_json::to_writer(
        &mut *clock,
        &Timing {
            id: row.id,
            arm: row.arm,
            seed: row.seed,
            passes: row.passes,
            elapsed_ns,
        },
    )?;
    writeln!(clock)?;
    serde_json::to_writer(&mut *output, &row)?;
    writeln!(output)?;
    Ok(())
}

fn read<T: serde::de::DeserializeOwned>() -> Result<Vec<T>, Box<dyn std::error::Error>> {
    io::stdin()
        .lock()
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut out = io::BufWriter::new(io::stdout().lock());
    match args.as_slice() {
        [command] if command == "fit" => {
            let rows: Vec<Train> = read()?;
            assert!(rows.len() == 384 && rows.windows(2).all(|p| p[0].id < p[1].id));
            let mut fits = Vec::new();
            for seed in SEEDS {
                for objective in [Objective::Denoise, Objective::Mask, Objective::Prefix] {
                    fits.push(train(&rows, seed, objective));
                }
            }
            serde_json::to_writer(
                &mut out,
                &Models {
                    fits,
                    prior: Prior::learn(&rows),
                },
            )?;
        }
        [command, split, model]
            if command == "predict" && matches!(split.as_str(), "dev" | "test") =>
        {
            let models: Models = serde_json::from_reader(std::fs::File::open(model)?)?;
            let queries: Vec<Query> = read()?;
            assert!(queries.windows(2).all(|p| p[0].id < p[1].id));
            let mut clock = io::BufWriter::new(io::stderr().lock());
            for query in &queries {
                let start = Instant::now();
                let slots = exact_choices(query, &models.prior);
                emit(
                    &mut out,
                    &mut clock,
                    Prediction {
                        split,
                        id: &query.id,
                        arm: "grammar",
                        seed: 0,
                        passes: 0,
                        slots,
                        model_calls: 0,
                        public_evals: 192,
                    },
                    start.elapsed().as_nanos(),
                )?;
                for fit in &models.fits {
                    assert_eq!(fit.network.len(), ACTIVE);
                    let modes: &[(&str, Schedule)] = match fit.objective {
                        Objective::Denoise => &[
                            ("denoise_reverse", Schedule::Reverse),
                            ("denoise_confidence", Schedule::Confidence),
                        ],
                        Objective::Mask => &[
                            ("mask_reverse", Schedule::Reverse),
                            ("mask_confidence", Schedule::Confidence),
                        ],
                        Objective::Prefix => &[("ar_block", Schedule::Blocks)],
                    };
                    for &(arm, schedule) in modes {
                        for passes in CALLS {
                            let start = Instant::now();
                            let slots = decode(query, fit, schedule, passes);
                            emit(
                                &mut out,
                                &mut clock,
                                Prediction {
                                    split,
                                    id: &query.id,
                                    arm,
                                    seed: fit.seed,
                                    passes,
                                    slots,
                                    model_calls: passes,
                                    public_evals: 0,
                                },
                                start.elapsed().as_nanos(),
                            )?;
                        }
                    }
                }
            }
            clock.flush()?;
        }
        _ => return Err("usage: violet-x18-edits fit | predict dev/test WEIGHTS".into()),
    }
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_heads_and_fit_have_the_declared_shapes() {
        assert_eq!(ACTIVE, 2_330);
        let probs = probabilities(&[2.0, 2.0]);
        assert_eq!(probs, [0.5, 0.5, 0.0, 0.0]);
        assert_eq!(choose_max(&probs[..2]), (0, 0.5));
    }

    #[test]
    fn masked_gradient_matches_central_differences() {
        let row = Train {
            id: "gradient".into(),
            p: [1, -2, 1, 1, -3, 2, -2, 1, 3],
            probes: [[2, -1, 8]; 6],
            slots: [3, 0, 1, 1],
        };
        let working = [MASK, 0, 1, MASK];
        let mut rng = Rng(7);
        let mut weights: Vec<_> = (0..ACTIVE).map(|_| (rng.unit() - 0.5) * 0.28).collect();
        let mut gradient = vec![0.0; ACTIVE];
        train_grad(&row, working, 0.7, &weights, &mut gradient);
        let x = score_features(row.p, row.probes, working);
        let loss = |w: &[f64]| {
            let (_, logits) = forward(w, &x);
            -0.7 * (probabilities(&logits[..4])[3].ln() + probabilities(&logits[8..])[1].ln())
        };
        for index in [0, FEATURES, HEAD + 3 * (WIDTH + 1) + 1, ACTIVE - 1] {
            let previous = weights[index];
            weights[index] = previous + 1e-5;
            let upper = loss(&weights);
            weights[index] = previous - 1e-5;
            let lower = loss(&weights);
            weights[index] = previous;
            assert!(((upper - lower) / 2e-5 - gradient[index]).abs() < 1e-8);
        }
    }

    #[test]
    fn one_call_crossed_schedules_cannot_change_the_patch() {
        let q = Query {
            id: "check".into(),
            p: [1, 2, 0, 1, 1, 1, 1, 1, 1],
            probes: [[0; 3]; 6],
        };
        let fit = Fit {
            seed: 11,
            objective: Objective::Mask,
            network: vec![0.0; ACTIVE],
            updates: 0,
            fitted_rows: 0,
        };
        assert_eq!(
            decode(&q, &fit, Schedule::Reverse, 1),
            decode(&q, &fit, Schedule::Confidence, 1)
        );
        assert_eq!(decode(&q, &fit, Schedule::Reverse, 4), [0, 0, 0, 0]);
    }
}
