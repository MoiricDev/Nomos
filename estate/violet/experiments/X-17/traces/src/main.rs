use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{self, BufRead, Write};
use std::time::Instant;

const INPUT: usize = 96;
const HIDDEN: usize = 24;
const WIDTH: usize = 16;
const BATCH: usize = 32;
const EPOCHS: usize = 36;
const SEEDS: [u64; 3] = [11, 23, 47];
const TEMPERATURE: f64 = 0.2;
const LEARNING_RATE: f64 = 0.003;
const VARIANCE_COEFFICIENT: f64 = 0.2;
const VARIANCE_FLOOR: f64 = 0.12;
type Vector = [f64; WIDTH];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    fn symmetric(&mut self, bound: f64) -> f64 {
        let unit = (self.next() >> 11) as f64 * (1.0 / (1_u64 << 53) as f64);
        (2.0 * unit - 1.0) * bound
    }

    fn shuffle(&mut self, values: &mut [usize]) {
        for i in (1..values.len()).rev() {
            values.swap(i, (self.next() % (i as u64 + 1)) as usize);
        }
    }
}

fn lexical_tokens(mut bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        let leading = bytes.iter().position(|ch| !ch.is_ascii_whitespace())?;
        bytes = &bytes[leading..];
        let head = bytes[0];
        let len = if head.is_ascii_alphabetic() || head == b'_' {
            bytes
                .iter()
                .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'_')
                .count()
        } else if head.is_ascii_digit() {
            bytes.iter().take_while(|b| b.is_ascii_digit()).count()
        } else {
            1
        };
        let (token, remaining) = bytes.split_at(len);
        bytes = remaining;
        Some(token)
    })
}

fn hash_into(mode: u8, first: &[u8], next: &[u8], features: &mut [f64; INPUT]) {
    let hash = [mode]
        .into_iter()
        .chain(first.iter().copied())
        .chain([0])
        .chain(next.iter().copied())
        .fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    features[(hash % INPUT as u64) as usize] += if hash >> 63 == 0 { 1.0 } else { -1.0 };
}

fn features(source: &str) -> [f64; INPUT] {
    let mut dense = [0.0; INPUT];
    let mut previous = None;
    for current in lexical_tokens(source.as_bytes()) {
        hash_into(0, current, &[], &mut dense);
        if let Some(prev) = previous {
            hash_into(1, prev, current, &mut dense);
        }
        previous = Some(current);
    }
    let norm = dense.iter().map(|x| x * x).sum::<f64>().sqrt().max(1.0);
    for value in &mut dense {
        *value /= norm;
    }
    dense
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Arm {
    Paired,
    Reconstruct,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Code {
    id: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrainingRow {
    id: String,
    source: String,
    trace: [i32; WIDTH],
}

struct Example {
    x: [f64; INPUT],
    trace: [i32; WIDTH],
    t: Vector,
}

#[derive(Deserialize, Serialize)]
struct Layer {
    input: usize,
    output: usize,
    weights: Vec<f64>,
}

impl Layer {
    fn new(rng: &mut Rng, input: usize, output: usize) -> Self {
        let scale = (6.0 / (input + output) as f64).sqrt();
        let mut weights = (0..input * output)
            .map(|_| rng.symmetric(scale))
            .collect::<Vec<_>>();
        weights.resize((input + 1) * output, 0.0);
        Self {
            input,
            output,
            weights,
        }
    }

    fn forward<const O: usize>(&self, input: &[f64]) -> [f64; O] {
        assert_eq!(O, self.output);
        assert_eq!(input.len(), self.input);
        std::array::from_fn(|index| {
            let row = &self.weights[index * self.input..(index + 1) * self.input];
            let bias = self.weights[self.input * self.output + index];
            (row.iter().zip(input).map(|(w, x)| w * x).sum::<f64>() + bias).tanh()
        })
    }

    fn backward<const I: usize>(
        &self,
        input: &[f64; I],
        output: &[f64],
        output_gradient: &[f64],
        gradient: &mut [f64],
    ) -> [f64; I] {
        let mut input_gradient = [0.0; I];
        for (index, (&value, &incoming)) in output.iter().zip(output_gradient).enumerate() {
            let signal = incoming * (1.0 - value * value);
            let start = index * I;
            let weights = &self.weights[start..start + I];
            let row = &mut gradient[start..start + I];
            for ((sum, &weight), (&sample, grad)) in input_gradient
                .iter_mut()
                .zip(weights)
                .zip(input.iter().zip(row))
            {
                *sum += signal * weight;
                *grad += signal * sample;
            }
            gradient[self.input * self.output + index] += signal;
        }
        input_gradient
    }
}

struct Optimizer {
    first: Vec<f64>,
    second: Vec<f64>,
}

impl Optimizer {
    fn new(length: usize) -> Self {
        Self {
            first: vec![0.0; length],
            second: vec![0.0; length],
        }
    }

    fn apply(&mut self, layer: &mut Layer, gradient: &[f64], step: i32) {
        let correction1 = 1.0 - 0.9_f64.powi(step);
        let correction2 = 1.0 - 0.999_f64.powi(step);
        for (((weight, first), second), &grad) in layer
            .weights
            .iter_mut()
            .zip(&mut self.first)
            .zip(&mut self.second)
            .zip(gradient)
        {
            *first = 0.9 * *first + 0.1 * grad;
            *second = 0.999 * *second + 0.001 * grad * grad;
            *weight -=
                LEARNING_RATE * (*first / correction1) / ((*second / correction2).sqrt() + 1e-8);
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Network {
    first: Layer,
    code: Layer,
    head: Layer,
}

impl Network {
    fn new(rng: &mut Rng) -> Self {
        Self {
            first: Layer::new(rng, INPUT, HIDDEN),
            code: Layer::new(rng, HIDDEN, WIDTH),
            head: Layer::new(rng, WIDTH, WIDTH),
        }
    }

    fn encode(&self, x: &[f64; INPUT]) -> ([f64; HIDDEN], Vector) {
        let hidden = self.first.forward(x);
        let code = self.code.forward(&hidden);
        (hidden, code)
    }
}

fn squared(a: &Vector, b: &Vector) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f64>()
}

fn losses(u: &[Vector], v: &[Vector], traces: &[[i32; WIDTH]]) -> (f64, Vec<Vector>, Vec<Vector>) {
    let n = u.len();
    let mut grad_u = vec![[0.; WIDTH]; n];
    let mut grad_v = vec![[0.; WIDTH]; n];
    let mut loss = 0.0;
    let flat = 1.0 / (n * WIDTH) as f64;
    let temperature_scale = 1.0 / (WIDTH as f64 * TEMPERATURE);
    let mut logits = vec![0.0; n];
    for i in 0..n {
        let x = &u[i];
        let y = &v[i];
        loss += squared(x, y) * flat;
        for k in 0..WIDTH {
            let gradient = (x[k] - y[k]) * 2.0 * flat;
            grad_u[i][k] += gradient;
            grad_v[i][k] -= gradient;
        }
        for (logit, target) in logits.iter_mut().zip(v) {
            *logit = -squared(x, target) * temperature_scale;
        }
        let highest = logits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let exp_sum = logits
            .iter()
            .map(|logit| (logit - highest).exp())
            .sum::<f64>();
        let positive_count = traces.iter().filter(|r| **r == traces[i]).count();
        let log_normalizer = highest + exp_sum.ln();
        for (j, target) in v.iter().enumerate() {
            let p = (logits[j] - highest).exp() / exp_sum;
            let y = if traces[i] == traces[j] {
                1.0 / positive_count as f64
            } else {
                0.0
            };
            loss -= y * (logits[j] - log_normalizer) / n as f64;
            let factor = -2.0 * temperature_scale * (p - y) / n as f64;
            for k in 0..WIDTH {
                let gradient = (x[k] - target[k]) * factor;
                grad_u[i][k] += gradient;
                grad_v[j][k] -= gradient;
            }
        }
    }
    (loss, grad_u, grad_v)
}

fn variance_floor(code: &[Vector], gradients: &mut [Vector]) -> f64 {
    let n = code.len() as f64;
    let mut total = 0.0;
    for k in 0..WIDTH {
        let mean = code.iter().map(|x| x[k]).sum::<f64>() / n;
        let std = (code.iter().map(|x| (x[k] - mean).powi(2)).sum::<f64>() / n + 1e-4).sqrt();
        let deficit = (VARIANCE_FLOOR - std).max(0.0);
        let weight = VARIANCE_COEFFICIENT / WIDTH as f64;
        total += weight * deficit * deficit;
        for (gradient, x) in gradients.iter_mut().zip(code) {
            gradient[k] -= 2.0 * weight * deficit * (x[k] - mean) / (n * std);
        }
    }
    total
}

#[derive(Deserialize, Serialize)]
struct View {
    unique_vectors: usize,
    covariance_trace: f64,
    participation_rank: f64,
}

fn describe(values: &[Vector]) -> View {
    let n = values.len() as f64;
    let means: Vector = std::array::from_fn(|k| values.iter().map(|v| v[k]).sum::<f64>() / n);
    let mut trace = 0.0;
    let mut power = 0.0;
    for i in 0..WIDTH {
        for j in 0..WIDTH {
            let cov = values
                .iter()
                .map(|v| (v[i] - means[i]) * (v[j] - means[j]))
                .sum::<f64>()
                / n;
            if i == j {
                trace += cov;
            }
            power += cov * cov;
        }
    }
    let unique = values
        .iter()
        .map(|v| v.map(f64::to_bits))
        .collect::<BTreeSet<_>>()
        .len();
    View {
        unique_vectors: unique,
        covariance_trace: trace,
        participation_rank: if power > 0.0 {
            trace * trace / power
        } else {
            0.0
        },
    }
}

#[derive(Deserialize, Serialize)]
struct Fit {
    arm: Arm,
    seed: u64,
    network: Network,
    updates: i32,
    examples: usize,
    active_parameters: usize,
    final_epoch_loss: f64,
    fit_wall_ms: f64,
    source_view: View,
    trace_view: View,
}

fn train(arm: Arm, seed: u64, data: &[Example]) -> Fit {
    let mut rng = Rng(seed);
    let mut network = Network::new(&mut rng);
    let started = Instant::now();
    let mut first_store = Optimizer::new(network.first.weights.len());
    let mut code_store = Optimizer::new(network.code.weights.len());
    let mut head_store = Optimizer::new(network.head.weights.len());
    let mut first_gradient = vec![0.0; network.first.weights.len()];
    let mut code_gradient = vec![0.0; network.code.weights.len()];
    let mut head_gradient = vec![0.0; network.head.weights.len()];
    let mut order: Vec<_> = (0..data.len()).collect();
    let mut step = 0;
    let mut final_epoch_loss = 0.0;
    for _ in 0..EPOCHS {
        rng.shuffle(&mut order);
        final_epoch_loss = 0.0;
        for indices in order.chunks(BATCH) {
            let items: Vec<_> = indices.iter().map(|&i| &data[i]).collect();
            let (hidden, code): (Vec<_>, Vec<_>) =
                items.iter().map(|row| network.encode(&row.x)).unzip();
            let trace: Vec<_> = items.iter().map(|row| row.trace).collect();
            let raw: Vec<_> = items.iter().map(|row| row.t).collect();
            let paired = matches!(arm, Arm::Paired);
            let head_input = if paired { &raw } else { &code };
            let transformed: Vec<Vector> = head_input
                .iter()
                .map(|row| network.head.forward(row))
                .collect();
            let (mut loss, du, dv) = if paired {
                losses(&code, &transformed, &trace)
            } else {
                losses(&transformed, &raw, &trace)
            };
            first_gradient.fill(0.0);
            code_gradient.fill(0.0);
            head_gradient.fill(0.0);
            let (mut enc_grads, head_grads) = if paired {
                (du, dv)
            } else {
                (vec![[0.0; WIDTH]; items.len()], du)
            };
            for i in 0..items.len() {
                let input_gradient = network.head.backward(
                    &head_input[i],
                    &transformed[i],
                    &head_grads[i],
                    &mut head_gradient,
                );
                if !paired {
                    enc_grads[i] = input_gradient;
                }
            }
            loss += variance_floor(&code, &mut enc_grads);
            assert!(loss.is_finite());
            for i in 0..items.len() {
                let g =
                    network
                        .code
                        .backward(&hidden[i], &code[i], &enc_grads[i], &mut code_gradient);
                network
                    .first
                    .backward(&items[i].x, &hidden[i], &g, &mut first_gradient);
            }
            step += 1;
            first_store.apply(&mut network.first, &first_gradient, step);
            code_store.apply(&mut network.code, &code_gradient, step);
            head_store.apply(&mut network.head, &head_gradient, step);
            final_epoch_loss += loss * items.len() as f64 / data.len() as f64;
        }
    }
    let source: Vec<_> = data.iter().map(|row| network.encode(&row.x).1).collect();
    let traces: Vec<_> = data
        .iter()
        .map(|row| match arm {
            Arm::Paired => network.head.forward(&row.t),
            Arm::Reconstruct => row.t,
        })
        .collect();
    Fit {
        arm,
        seed,
        active_parameters: network.first.weights.len()
            + network.code.weights.len()
            + network.head.weights.len(),
        network,
        updates: step,
        examples: data.len(),
        final_epoch_loss,
        fit_wall_ms: started.elapsed().as_secs_f64() * 1000.0,
        source_view: describe(&source),
        trace_view: describe(&traces),
    }
}

#[derive(Serialize)]
struct Prediction<'a> {
    split: &'a str,
    arm: Arm,
    seed: u64,
    id: &'a str,
    embedding: Vector,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let mut out = io::BufWriter::new(io::stdout().lock());
    let input = io::stdin().lock();
    match args.as_slice() {
        [mode] if mode == "fit" => {
            let mut ids = BTreeSet::new();
            let data = input
                .lines()
                .map(|line| -> Result<Example, Box<dyn std::error::Error>> {
                    let row: TrainingRow = serde_json::from_str(&line?)?;
                    assert!(ids.insert(row.id) && !row.source.is_empty());
                    let t = row.trace.map(|n| f64::from(n) / (8.0 + f64::from(n).abs()));
                    Ok(Example {
                        x: features(&row.source),
                        trace: row.trace,
                        t,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            assert_eq!(data.len(), 768);
            let mut fit = Vec::new();
            for (index, seed) in SEEDS.into_iter().enumerate() {
                let arms = [Arm::Paired, Arm::Reconstruct];
                for arm in [arms[index % 2], arms[1 - index % 2]] {
                    fit.push(train(arm, seed, &data));
                }
            }
            serde_json::to_writer(&mut out, &fit)?;
        }
        [mode, split, checkpoint]
            if mode == "infer" && matches!(split.as_str(), "dev" | "test") =>
        {
            let path = std::fs::File::open(checkpoint)?;
            let fit: Vec<Fit> = serde_json::from_reader(path)?;
            let mut seen = BTreeSet::new();
            for line in input.lines() {
                let row: Code = serde_json::from_str(&line?)?;
                assert!(seen.insert(row.id.clone()) && !row.source.is_empty());
                let x = features(&row.source);
                for model in &fit {
                    let embedding = model.network.encode(&x).1;
                    assert!(embedding.iter().all(|v| v.is_finite()));
                    serde_json::to_writer(
                        &mut out,
                        &Prediction {
                            split,
                            arm: model.arm,
                            seed: model.seed,
                            id: &row.id,
                            embedding,
                        },
                    )?;
                    out.write_all(b"\n")?;
                }
            }
            assert_eq!(seen.len(), if split == "dev" { 192 } else { 576 });
        }
        _ => panic!("usage: violet-x17-traces fit | infer <dev|test> <checkpoint>"),
    }
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_pair_gradient_matches_finite_difference_with_duplicate_traces() {
        let u = [[0.3; WIDTH], [-0.3; WIDTH], [0.1; WIDTH]];
        let v = [[-0.1; WIDTH], [-0.1; WIDTH], [0.7; WIDTH]];
        let traces = [[0; WIDTH], [0; WIDTH], [1; WIDTH]];
        let (_, du, dv) = losses(&u, &v, &traces);
        let h = 1e-6;
        let mut plus = u;
        let mut minus = u;
        plus[2][6] += h;
        minus[2][6] -= h;
        let grad = (losses(&plus, &v, &traces).0 - losses(&minus, &v, &traces).0) / (2.0 * h);
        assert!((grad - du[2][6]).abs() < 1e-7);
        let mut plus = v;
        let mut minus = v;
        plus[0][3] += h;
        minus[0][3] -= h;
        let grad = (losses(&u, &plus, &traces).0 - losses(&u, &minus, &traces).0) / (2.0 * h);
        assert!((grad - dv[0][3]).abs() < 1e-7);
    }
}
