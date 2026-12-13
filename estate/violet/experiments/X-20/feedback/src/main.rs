use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};

const MAX_VERTICES: usize = 32;
const SENTINEL: f64 = 64.0;
const SEEDS: [u64; 3] = [11, 23, 47];
const FIT_MODES: [Transport; 5] = [
    Transport::Float,
    Transport::Grid(2),
    Transport::Grid(4),
    Transport::Grid(6),
    Transport::Grid(8),
];
const STEPS: [usize; 3] = [1, 3, 5];
const EPOCHS: usize = 30;
const BATCH: usize = 32;
type Params = [f64; 3];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Graph {
    n: usize,
    edges: Vec<[usize; 3]>,
    source: usize,
    target: usize,
    threshold: usize,
}

impl Graph {
    fn validate(&self) {
        assert!((2..=MAX_VERTICES).contains(&self.n));
        assert!(self.source < self.n && self.target < self.n && self.source != self.target);
        assert!((1..=45).contains(&self.threshold) && (1..=64).contains(&self.edges.len()));
        let mut seen = [[false; MAX_VERTICES]; MAX_VERTICES];
        for &[u, v, w] in &self.edges {
            assert!(u < self.n && v < self.n && u != v && (1..=9).contains(&w));
            assert!(v != self.source && !seen[u][v]);
            seen[u][v] = true;
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Train {
    id: String,
    graph: Graph,
    cost: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    id: String,
    graph: Graph,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Transport {
    Float,
    Grid(u8),
    Reset,
}

impl Transport {
    fn key(self) -> &'static str {
        match self {
            Self::Float => "float",
            Self::Grid(2) => "q2",
            Self::Grid(4) => "q4",
            Self::Grid(6) => "q6",
            Self::Grid(8) => "q8",
            _ => unreachable!("unregistered fit transport"),
        }
    }

    fn carrier(self, state: Cell) -> Cell {
        if let Self::Grid(bits) = self
            && state.cost < SENTINEL
        {
            let steps = f64::from((1u16 << bits) - 1);
            let code = (state.cost * steps / 63.0).round();
            return Cell {
                cost: code * 63.0 / steps,
                ..state
            };
        }
        state
    }
}

#[derive(Clone, Copy)]
struct Cell {
    cost: f64,
    grad: Params,
}

const UNREACHED: Cell = Cell {
    cost: SENTINEL,
    grad: [0.0; 3],
};
const SOURCE: Cell = Cell {
    cost: 0.0,
    grad: [0.0; 3],
};

struct Pass {
    state: [Cell; MAX_VERTICES],
    origin_edge: [Option<usize>; MAX_VERTICES],
}

fn simulate<const TRACK: bool>(
    g: &Graph,
    p: Params,
    t: usize,
    mode: Transport,
) -> (Vec<Pass>, usize) {
    let mut initial = [UNREACHED; MAX_VERTICES];
    initial[g.source] = SOURCE;
    let mut input = initial;
    let mut passes = Vec::with_capacity(t);
    let mut visits = 0;
    for step in 0..t {
        let mut output = input;
        let mut parents = [None; MAX_VERTICES];
        for (i, &[u, v, w]) in g.edges.iter().enumerate() {
            visits += 1;
            let src = input[u];
            let raw = p[0] * src.cost + p[1] * w as f64 + p[2];
            let cost = raw.clamp(0.0, 63.0);
            if src.cost >= SENTINEL || cost >= output[v].cost {
                continue;
            }
            let mut grad = [0.0; 3];
            if TRACK && (0.0..63.0).contains(&raw) {
                grad = std::array::from_fn(|k| p[0] * src.grad[k]);
                grad[0] += src.cost;
                grad[1] += w as f64;
                grad[2] += 1.0;
            }
            output[v] = Cell { cost, grad };
            parents[v] = Some(i);
        }
        passes.push(Pass {
            state: output,
            origin_edge: parents,
        });
        if step + 1 < t {
            input = if matches!(mode, Transport::Reset) {
                initial
            } else {
                output.map(|cell| mode.carrier(cell))
            };
        }
    }
    (passes, visits)
}

fn witness(graph: &Graph, passes: &[Pass], mode: Transport) -> Vec<usize> {
    let mut at = graph.target;
    let mut path = vec![at];
    let inspect = if matches!(mode, Transport::Reset) {
        1
    } else {
        passes.len()
    };
    for pass in passes.iter().rev().take(inspect) {
        if let Some(i) = pass.origin_edge[at] {
            at = graph.edges[i][0];
            path.push(at);
        }
    }
    if at != graph.source {
        return Vec::new();
    }
    path.reverse();
    path
}

fn accumulate(acc: &mut Params, actual: Cell, expected: f64, factor: f64) {
    let error = (actual.cost - expected) * factor;
    for (gradient, value) in acc.iter_mut().zip(actual.grad) {
        *gradient += error * value;
    }
}

fn per_case(row: &Train, trace: Option<&[Pass]>, params: Params, mode: Transport) -> Params {
    let (predicted, _) = simulate::<true>(&row.graph, params, 3, mode);
    let mut grad = [0.0; 3];
    accumulate(
        &mut grad,
        predicted[2].state[row.graph.target],
        row.cost,
        1.0 / 64.0,
    );
    if let Some(trace) = trace {
        let mut trace_grad = [0.0; 3];
        let mut count = 0;
        for (pred, reference) in predicted.iter().zip(trace) {
            for vertex in 0..row.graph.n {
                if vertex != row.graph.source && reference.state[vertex].cost < SENTINEL {
                    accumulate(
                        &mut trace_grad,
                        pred.state[vertex],
                        reference.state[vertex].cost,
                        1.0 / 64.0,
                    );
                    count += 1;
                }
            }
        }
        assert!(count > 0);
        for (value, hint) in grad.iter_mut().zip(trace_grad) {
            *value += hint / f64::from(count);
        }
    }
    grad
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
}

#[derive(Serialize, Deserialize)]
struct Fit {
    seed: u64,
    trace: bool,
    mode: Transport,
    params: Params,
    updates: u32,
    fit_edge_visits: usize,
}

fn train(rows: &[Train], traces: &[Vec<Pass>], seed: u64, mode: Transport, trace: bool) -> Fit {
    let mut rng = Rng(seed);
    let mut params = [
        0.82 + 0.36 * rng.unit(),
        0.82 + 0.36 * rng.unit(),
        (rng.unit() - 0.5) * 0.3,
    ];
    let mut momentum = [0.0; 3];
    let mut variance = [0.0; 3];
    let mut updates = 0i32;
    let mut order: Vec<_> = (0..rows.len()).collect();
    for _ in 0..EPOCHS {
        for i in (1..order.len()).rev() {
            let j = rng.next() as usize % (i + 1);
            order.swap(i, j);
        }
        for batch in order.chunks(BATCH) {
            let mut gradient: Params = [0.0; 3];
            for &i in batch {
                let hint = trace.then_some(traces[i].as_slice());
                let local = per_case(&rows[i], hint, params, mode);
                for (sum, value) in gradient.iter_mut().zip(local) {
                    *sum += value / batch.len() as f64;
                }
            }
            updates += 1;
            for k in 0..3 {
                momentum[k] = 0.9 * momentum[k] + 0.1 * gradient[k];
                variance[k] = 0.999 * variance[k] + 0.001 * gradient[k] * gradient[k];
                let m_hat = momentum[k] / (1.0 - 0.9_f64.powi(updates));
                let v_hat = variance[k] / (1.0 - 0.999_f64.powi(updates));
                params[k] -= 0.008 * m_hat / (v_hat.sqrt() + 1e-8);
            }
            params[0] = params[0].clamp(0.5, 1.5);
            params[1] = params[1].clamp(0.5, 1.5);
            params[2] = params[2].clamp(-0.35, 0.35);
        }
    }
    Fit {
        seed,
        trace,
        mode,
        params,
        updates: updates as u32,
        fit_edge_visits: 3 * EPOCHS * rows.iter().map(|r| r.graph.edges.len()).sum::<usize>(),
    }
}

#[derive(Serialize)]
struct Prediction<'a> {
    split: &'a str,
    id: &'a str,
    arm: &'a str,
    seed: u64,
    steps: usize,
    yes: bool,
    path: Vec<usize>,
    edge_visits: usize,
}

fn emit(
    output: &mut impl Write,
    query: &Query,
    split: &str,
    (arm, seed, p, mode): (&str, u64, Params, Transport),
) -> Result<(), Box<dyn std::error::Error>> {
    for steps in STEPS {
        let (passes, edge_visits) = simulate::<false>(&query.graph, p, steps, mode);
        let cost = passes[steps - 1].state[query.graph.target].cost;
        let record = Prediction {
            split,
            id: &query.id,
            arm,
            seed,
            steps,
            yes: cost <= query.graph.threshold as f64 + 0.5,
            path: witness(&query.graph, &passes, mode),
            edge_visits,
        };
        serde_json::to_writer(&mut *output, &record)?;
        writeln!(output)?;
    }
    Ok(())
}

fn read_input<T: serde::de::DeserializeOwned>() -> Result<Vec<T>, Box<dyn std::error::Error>> {
    io::stdin()
        .lock()
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut output = io::BufWriter::new(io::stdout().lock());
    match args.as_slice() {
        [command] if command == "fit" => {
            let rows: Vec<Train> = read_input()?;
            assert!(rows.len() == 640 && rows.windows(2).all(|pair| pair[0].id < pair[1].id));
            let traces: Vec<_> = rows
                .iter()
                .map(|row| {
                    row.graph.validate();
                    let (trace, _) =
                        simulate::<false>(&row.graph, [1.0, 1.0, 0.0], 3, Transport::Float);
                    assert_eq!(trace[2].state[row.graph.target].cost, row.cost);
                    trace
                })
                .collect();
            let mut fits = Vec::new();
            for seed in SEEDS {
                for trace in [false, true] {
                    for mode in FIT_MODES {
                        fits.push(train(&rows, &traces, seed, mode, trace));
                    }
                }
            }
            serde_json::to_writer(&mut output, &fits)?;
        }
        [command, split, path]
            if command == "predict" && matches!(split.as_str(), "dev" | "test") =>
        {
            let fits: Vec<Fit> = serde_json::from_reader(std::fs::File::open(path)?)?;
            let rows: Vec<Query> = read_input()?;
            assert!(rows.windows(2).all(|pair| pair[0].id < pair[1].id));
            for row in &rows {
                row.graph.validate();
                emit(
                    &mut output,
                    row,
                    split,
                    ("exact", 0, [1.0, 1.0, 0.0], Transport::Float),
                )?;
                for fit in &fits {
                    let key = fit.mode.key();
                    if fit.trace {
                        let arm = format!("trace_{key}");
                        emit(
                            &mut output,
                            row,
                            split,
                            (&arm, fit.seed, fit.params, fit.mode),
                        )?;
                    } else {
                        emit(
                            &mut output,
                            row,
                            split,
                            (key, fit.seed, fit.params, fit.mode),
                        )?;
                        if matches!(fit.mode, Transport::Float) {
                            emit(
                                &mut output,
                                row,
                                split,
                                ("float_reset", fit.seed, fit.params, Transport::Reset),
                            )?;
                            for cast in FIT_MODES.into_iter().skip(1) {
                                let arm = format!("float_cast_{}", cast.key());
                                emit(&mut output, row, split, (&arm, fit.seed, fit.params, cast))?;
                            }
                        }
                    }
                }
            }
        }
        _ => return Err("usage: violet-x20-feedback fit | predict dev/test FIT".into()),
    }
    output.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> Graph {
        Graph {
            n: 4,
            edges: vec![[0, 1, 3], [1, 2, 2], [0, 3, 9]],
            source: 0,
            target: 2,
            threshold: 5,
        }
    }

    #[test]
    fn paths_require_current_carrier_and_preserve_equal_work() {
        let g = graph();
        let (live, live_visits) = simulate::<false>(&g, [1.0, 1.0, 0.0], 3, Transport::Grid(6));
        assert_eq!(live[2].state[2].cost, 5.0);
        assert_eq!(witness(&g, &live, Transport::Grid(6)), [0, 1, 2]);
        let (reset, reset_visits) = simulate::<false>(&g, [1.0, 1.0, 0.0], 3, Transport::Reset);
        assert_eq!(reset[2].state[2].cost, SENTINEL);
        assert!(witness(&g, &reset, Transport::Reset).is_empty());
        assert_eq!(live_visits, reset_visits);
        assert_eq!(live_visits, 9);
    }

    #[test]
    fn cell_gradient_matches_central_difference_without_quantization() {
        let g = graph();
        let p = [0.9, 1.1, 0.1];
        let (passes, _) = simulate::<true>(&g, p, 3, Transport::Float);
        let d = passes[2].state[2].grad;
        for i in 0..3 {
            let predict = |delta| {
                let mut params = p;
                params[i] += delta;
                simulate::<false>(&g, params, 3, Transport::Float).0[2].state[2].cost
            };
            assert!(((predict(1e-5) - predict(-1e-5)) / 2e-5 - d[i]).abs() < 1e-8);
        }
    }
}
