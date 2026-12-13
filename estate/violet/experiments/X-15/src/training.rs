use crate::model::{Affine, MAX_VERTICES, MAX_WIDTH, Model, ModelFile, Network, PRIMARY_STEPS,
                   RANDOM_SEED, Schedule, Tape, logistic_features, node_input};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::Path;
use violet_x15::{Graph, LabeledRoot, Result, Rng, read_json, write_json};

const BATCH_ROOTS: usize = 16;
const TRAIN_ROOTS: usize = 512;
const INIT_STREAM: u64 = 0x696e69742d763031;
const ORDER_STREAM: u64 = 0x6f726465722d7631;
const SEEDS: [u64; 5] = [11, 29, 47, 67, 89];

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Arm {
    Alternating,
    Synchronous,
    SingleForward,
    Logistic,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    arm: Arm,
    width: Option<usize>,
    learning_rate: Option<f32>,
    seed: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrainingInput {
    config: Config,
    roots: Vec<LabeledRoot>,
}

struct NeuralSettings {
    schedule: Schedule,
    width: usize,
    steps: usize,
    epochs: usize,
    supervision: &'static [usize],
    learning_rate: f32,
}

impl Config {
    fn settings(self) -> Result<Option<NeuralSettings>> {
        if !SEEDS.contains(&self.seed) {
            return Err("unregistered fit seed".into());
        }
        let schedule = match self.arm {
            Arm::Alternating => Schedule::Alternating,
            Arm::Synchronous => Schedule::Synchronous,
            Arm::SingleForward => Schedule::SingleForward,
            Arm::Logistic if self.width.is_none() && self.learning_rate.is_none() => return Ok(None),
            Arm::Logistic => return Err("logistic must not receive neural hyperparameters".into()),
        };
        let width = self.width.filter(|width| matches!(width, 16 | 32)).ok_or("unregistered width")?;
        let learning_rate = self.learning_rate.filter(|&rate| rate == 0.001 || rate == 0.003)
            .ok_or("unregistered learning rate")?;
        let (steps, epochs, supervision): (_, _, &'static [usize]) = if schedule == Schedule::SingleForward {
            (1, 144, &[1])
        } else {
            (PRIMARY_STEPS, 12, &[4, 8, 12])
        };
        Ok(Some(NeuralSettings { schedule, width, steps, epochs, supervision, learning_rate }))
    }
}

impl TrainingInput {
    fn load(path: &Path) -> Result<Self> {
        let input: Self = read_json(path)?;
        if input.roots.len() != TRAIN_ROOTS {
            return Err("training input must contain exactly 512 roots".into());
        }
        for pair in &input.roots {
            if pair[0].reachable == pair[1].reachable {
                return Err("each training root must have both classes".into());
            }
            for label in pair {
                if !(16..=MAX_VERTICES).contains(&label.case.vertices) {
                    return Err("training graph outside registered vertex bounds".into());
                }
                label.case.validate()?;
            }
        }
        Ok(input)
    }
}

fn initialize(width: usize, seed: u64) -> Network {
    let layout = crate::model::Layout::new(width);
    let mut rng = Rng::new(seed ^ INIT_STREAM);
    let mut parameters = vec![0.0; layout.count];
    for affine in [layout.encoder, layout.hidden, layout.proposal, layout.head] {
        let limit = (6.0 / (affine.inputs + affine.outputs) as f32).sqrt();
        for value in &mut parameters[affine.start..affine.bias_start()] {
            let fraction = (rng.next_u64() >> 40) as f32 / 16_777_216.0;
            *value = (2.0 * fraction - 1.0) * limit;
        }
    }
    Network { width, parameters }
}

fn order(seed: u64, epochs: u32, roots: usize) -> Vec<Vec<usize>> {
    let mut rng = Rng::new(seed ^ ORDER_STREAM);
    (0..epochs).map(|_| {
        let mut indexes: Vec<_> = (0..roots).collect();
        rng.shuffle(&mut indexes);
        indexes
    }).collect()
}

fn sigmoid(logit: f32) -> f32 {
    if logit >= 0.0 {
        1.0 / (1.0 + (-logit).exp())
    } else {
        let e = logit.exp();
        e / (1.0 + e)
    }
}

fn bce(logit: f32, label: f32) -> f32 {
    logit.max(0.0) - label * logit + (-logit.abs()).exp().ln_1p()
}

fn affine_backward(
    affine: Affine, params: &[f32], input: &[f32], derivative: &[f32],
    input_derivative: &mut [f32], grad: &mut [f32],
) {
    let (weights_grad, bias_grad) = grad.split_at_mut(affine.bias_start());
    for (bias, &dy) in bias_grad.iter_mut().zip(derivative) {
        *bias += dy;
    }
    let weights = &params[affine.start..affine.bias_start()];
    let weights_grad = &mut weights_grad[affine.start..];
    for (((dx, &x), weights_row), grad_row) in input_derivative.iter_mut().zip(input)
        .zip(weights.chunks_exact(affine.outputs)).zip(weights_grad.chunks_exact_mut(affine.outputs)) {
        for ((gw, &w), &dy) in grad_row.iter_mut().zip(weights_row).zip(derivative) {
            *dx += w * dy;
            *gw += x * dy;
        }
    }
}

fn accumulate_graph(
    graph: &Graph, label: bool, network: &Network, settings: &NeuralSettings,
    tape: &mut Tape, grad: &mut [f32],
) -> f32 {
    let (width, plane) = tape.widths;
    let params = &network.parameters;
    let layout = network.layout();
    tape.forward(graph, network, settings.schedule, settings.steps);
    let label = f32::from(u8::from(label));
    let loss_scale = 1.0 / settings.supervision.len() as f32;
    let mut loss = 0.0;
    let mut current = [0.0; MAX_VERTICES * MAX_WIDTH];
    let mut previous = [0.0; MAX_VERTICES * MAX_WIDTH];
    let mut d_encoding = [0.0; MAX_VERTICES * MAX_WIDTH];
    let mut d_incoming = [0.0; MAX_VERTICES * MAX_WIDTH];
    let mut input = [0.0; 3 * MAX_WIDTH];
    let mut hidden_derivative = [0.0; MAX_WIDTH];
    let mut proposed_derivative = [0.0; MAX_WIDTH];
    let mut input_derivative = [0.0; 3 * MAX_WIDTH];
    for step in (1..=settings.steps).rev() {
        if settings.supervision.contains(&step) {
            let logit = tape.logit(graph, network, step);
            let target_end = (graph.target + 1) * width;
            let answer = tape.answer(graph.target, step);
            let head_derivative = (sigmoid(logit) - label) * loss_scale;
            loss += bce(logit, label) * loss_scale;
            affine_backward(layout.head, params, answer, &[head_derivative],
                            &mut current[target_end - width / 2..target_end], grad);
        }
        let offset = (step - 1) * plane;
        let old_states = &tape.states[offset..offset + plane];
        let incoming = &tape.incoming[offset..offset + plane];
        let hidden = &tape.hidden[offset..offset + plane];
        let updated = settings.schedule.write_range(step, width);
        previous[..plane].copy_from_slice(&current[..plane]);
        proposed_derivative[..width].fill(0.0);
        for node in 0..graph.vertices {
            let start = node * width;
            let end = start + width;
            let update = start + updated.start..start + updated.end;
            proposed_derivative[updated.clone()].copy_from_slice(&current[update.clone()]);
            previous[update].fill(0.0);

            hidden_derivative[..width].fill(0.0);
            let hidden_row = &hidden[start..end];
            affine_backward(layout.proposal, params, hidden_row, &proposed_derivative[..width],
                            &mut hidden_derivative[..width], grad);
            for (dh, &h) in hidden_derivative[..width].iter_mut().zip(hidden_row) {
                *dh *= 1.0 - h * h;
            }

            input[..width].copy_from_slice(&old_states[start..end]);
            input[width..2 * width].copy_from_slice(&tape.encoding[start..end]);
            input[2 * width..3 * width].copy_from_slice(&incoming[start..end]);
            input_derivative[..3 * width].fill(0.0);
            affine_backward(layout.hidden, params, &input[..3 * width], &hidden_derivative[..width],
                            &mut input_derivative[..3 * width], grad);
            for lane in 0..width {
                previous[start + lane] += input_derivative[lane];
                d_encoding[start + lane] += input_derivative[width + lane];
                d_incoming[start + lane] = input_derivative[2 * width + lane];
            }
        }

        for &[u, v] in &graph.edges {
            for lane in 0..width {
                let derivative = d_incoming[v * width + lane];
                previous[u * width + lane] += derivative;
                d_encoding[u * width + lane] += derivative;
            }
        }
        std::mem::swap(&mut current, &mut previous);
    }

    for node in 0..graph.vertices {
        let start = node * width;
        affine_backward(layout.encoder, params, &node_input(graph, node),
                        &d_encoding[start..start + width], &mut [0.0; 3], grad);
    }
    loss
}

#[derive(Serialize)]
struct FitMetrics {
    config: Config,
    epochs: usize,
    parameters: usize,
    forward_and_backward_macs: u64,
    batch_updates: usize,
    final_epoch_mean_loss: Option<f32>,
}

struct Adam {
    first: Vec<f32>,
    second: Vec<f32>,
    updates: usize,
    beta1_power: f32,
    beta2_power: f32,
}

impl Adam {
    fn new(len: usize) -> Self {
        Self { first: vec![0.0; len], second: vec![0.0; len],
               updates: 0, beta1_power: 1.0, beta2_power: 1.0 }
    }

    fn step(&mut self, params: &mut [f32], grad: &[f32], scale: f32, learning_rate: f32) {
        const BETA1: f32 = 0.9;
        const BETA2: f32 = 0.999;
        self.beta1_power *= BETA1;
        self.beta2_power *= BETA2;
        self.updates += 1;
        for (((param, &grad), first), second) in params.iter_mut().zip(grad)
            .zip(&mut self.first).zip(&mut self.second) {
            let g = grad * scale;
            *first = BETA1 * *first + (1.0 - BETA1) * g;
            *second = BETA2 * *second + (1.0 - BETA2) * g * g;
            let m = *first / (1.0 - self.beta1_power);
            let v = *second / (1.0 - self.beta2_power);
            *param -= learning_rate * m / (v.sqrt() + 1e-8);
        }
    }
}

fn fit_neural(input: &TrainingInput, settings: &NeuralSettings) -> Result<(Model, FitMetrics)> {
    let mut network = initialize(settings.width, input.config.seed);
    let mut optimizer = Adam::new(network.parameters.len());
    let mut grad = vec![0.0; network.parameters.len()];
    let mut tapes: Vec<_> = (16..=MAX_VERTICES).map(|vertices| {
        let graph = Graph { vertices, edges: Vec::new(), source: 0, target: 0 };
        Tape::new(&graph, settings.width, settings.steps)
    }).collect();
    let mut loss = 0.0;
    let mut macs = 0;
    let width = settings.width;
    for epoch in order(input.config.seed, settings.epochs as u32, input.roots.len()) {
        loss = 0.0;
        for batch in epoch.chunks(BATCH_ROOTS) {
            grad.fill(0.0);
            for &root_index in batch {
                for label in &input.roots[root_index] {
                    let graph = &label.case;
                    loss += accumulate_graph(graph, label.reachable, &network, settings,
                                             &mut tapes[graph.vertices - 16], &mut grad);
                    let affine_macs = graph.vertices * (3 * width + settings.steps * 4 * width * width)
                        + settings.supervision.len() * (width / 2);
                    macs += 3 * affine_macs as u64;
                }
            }
            optimizer.step(&mut network.parameters, &grad, 1.0 / (2 * batch.len()) as f32,
                           settings.learning_rate);
        }
        if !loss.is_finite() || network.parameters.iter().any(|x| !x.is_finite()) {
            return Err("nonfinite training loss or parameter".into());
        }
    }
    let metrics = FitMetrics {
        config: input.config, epochs: settings.epochs, parameters: network.parameters.len(),
        forward_and_backward_macs: macs, batch_updates: optimizer.updates,
        final_epoch_mean_loss: Some(loss / (2 * input.roots.len()) as f32),
    };
    Ok((Model::Neural { schedule: settings.schedule, steps: settings.steps, network }, metrics))
}

fn fit_logistic(input: &TrainingInput) -> (Model, FitMetrics) {
    let mut cases: Vec<_> = input.roots.iter().flatten().map(|labeled| {
        (logistic_features(&labeled.case), f32::from(u8::from(labeled.reachable)))
    }).collect();
    let count = cases.len() as f32;
    let mut mean = [0.0; 7];
    for (features, _) in &cases {
        for i in 0..7 {
            mean[i] += features[i] / count;
        }
    }
    let mut scale = [0.0_f32; 7];
    for (features, _) in &cases {
        for i in 0..7 {
            let centered = features[i] - mean[i];
            scale[i] += centered * centered / count;
        }
    }
    for s in &mut scale {
        *s = if *s == 0.0 { 1.0 } else { s.sqrt() };
    }
    for (features, _) in &mut cases {
        for i in 0..7 {
            features[i] = (features[i] - mean[i]) / scale[i];
        }
    }
    let mut weights = [0.0_f32; 7];
    let mut bias = 0.0;
    for _ in 0..100 {
        let mut update = [0.0; 7];
        let mut bias_update = 0.0;
        for pair in cases.chunks_exact(2) {
            let gradients: [f32; 2] = std::array::from_fn(|index| {
                let (features, y) = &pair[index];
                let logit = bias + weights.iter().zip(features).map(|(w, x)| w * x).sum::<f32>();
                sigmoid(logit) - y
            });
            bias_update += gradients[0] + gradients[1];
            for i in 0..7 {
                update[i] += pair[0].0[i] * gradients[0] + pair[1].0[i] * gradients[1];
            }
        }
        for i in 0..7 {
            weights[i] -= 0.05 * (update[i] / count + 0.01 * weights[i]);
        }
        bias -= 0.05 * bias_update / count;
    }
    let metrics = FitMetrics {
        config: input.config, epochs: 100, parameters: 8, batch_updates: 100,
        forward_and_backward_macs: (cases.len() * 7 * 2 * 100) as u64, final_epoch_mean_loss: None,
    };
    (Model::Logistic { mean, scale, weights, bias }, metrics)
}

pub fn run(args: Vec<OsString>) -> Result<()> {
    let Some(command) = args.first().and_then(|arg| arg.to_str()) else {
        return Err("usage: x15-fit fit TRAIN MODEL | plan TRAIN ORDER | truncate MODEL STEPS OUT | baseline ARM OUT | check".into());
    };
    match (command, &args[1..]) {
        ("check", []) => {
            checks::deterministic_one_step_and_held_answer();
            checks::central_difference_matches_both_schedules();
            println!(r#"{{"one_step_replay":true,"held_blocks":true,"central_difference":true}}"#);
        }
        ("fit", [path, output]) => {
            let start = std::time::Instant::now();
            let input = TrainingInput::load(Path::new(path))?;
            let (model, metrics) = match input.config.settings()? {
                Some(settings) => fit_neural(&input, &settings)?,
                None => fit_logistic(&input),
            };
            write_json(output, &ModelFile { schema: 1, model })?;
            println!("{}", serde_json::json!({
                "fit": metrics, "elapsed_seconds": start.elapsed().as_secs_f64(),
            }));
        }
        ("plan", [path, output]) => {
            let input = TrainingInput::load(Path::new(path))?;
            let indexes = match input.config.settings()? {
                Some(settings) => order(input.config.seed, settings.epochs as u32, input.roots.len()),
                None => vec![(0..input.roots.len()).collect(); 100],
            };
            write_json(output, &indexes)?;
        }
        ("truncate", [path, steps, output]) => {
            let mut artifact = ModelFile::load(Path::new(path))?;
            let steps: usize = steps.to_str().ok_or("invalid step argument")?.parse()?;
            let Model::Neural { schedule, steps: model_steps, .. } = &mut artifact.model else {
                return Err("only recurrent models can be truncated".into());
            };
            if *schedule == Schedule::SingleForward || *model_steps != PRIMARY_STEPS || !matches!(steps, 1 | 4 | 8) {
                return Err("truncation expects a primary recurrent model and step 1, 4 or 8".into());
            }
            *model_steps = steps;
            write_json(output, &artifact)?;
        }
        ("baseline", [arm, output]) => {
            let model = match arm.to_str() {
                Some("bfs") => Model::Bfs,
                Some("majority") => Model::Majority,
                Some("random") => Model::Random { seed: RANDOM_SEED },
                _ => return Err("unknown deterministic baseline".into()),
            };
            write_json(output, &ModelFile { schema: 1, model })?;
        }
        _ => return Err("usage: x15-fit fit TRAIN MODEL | plan TRAIN ORDER | truncate MODEL STEPS OUT | baseline ARM OUT | check".into()),
    }
    Ok(())
}

mod checks {
    use super::*;
    use crate::model::predict;

    fn example() -> Graph {
        Graph { vertices: 5, source: 0, target: 4, edges: vec![[0, 1], [1, 2], [2, 4], [2, 1], [3, 4]] }
    }

    pub(super) fn deterministic_one_step_and_held_answer() {
        let graph = example();
        let graph_with_source_edge = Graph {
            edges: vec![[0, 1], [1, 2], [2, 4], [2, 1], [0, 4]],
            ..graph.clone()
        };
        let network = initialize(16, 11);
        let logits = |graph: &Graph, schedule| {
            let mut tape = Tape::new(graph, 16, 1);
            tape.forward(graph, &network, schedule, 1);
            (tape.logit(graph, &network, 1), tape.states)
        };
        let (plain, state) = logits(&graph, Schedule::SingleForward);
        let (changed, _) = logits(&graph_with_source_edge, Schedule::SingleForward);
        assert_ne!(plain, changed);
        assert_eq!((plain, state), logits(&graph, Schedule::SingleForward));
        let (held, alternating) = logits(&graph, Schedule::Alternating);
        assert_eq!(held, 0.0);
        assert!(!predict(&graph, &Model::Neural { schedule: Schedule::Alternating, steps: 1,
                                               network: initialize(16, 11) }).unwrap());
        assert!(alternating[5 * 16..].chunks_exact(16).all(|row| row[8..] == [0.0; 8]));
        assert!(alternating[5 * 16..].chunks_exact(16).any(|row| row[..8] != [0.0; 8]));
        let mut tape = Tape::new(&graph, 16, 4);
        tape.forward(&graph, &network, Schedule::Alternating, 4);
        let (_, plane) = tape.widths;
        let (before, after) = tape.states[3 * plane..].split_at(plane);
        assert!(before.chunks_exact(16).zip(after.chunks_exact(16)).all(|(prev, next)| prev[..8] == next[..8]));
        assert!(before.chunks_exact(16).zip(after.chunks_exact(16)).any(|(prev, next)| prev[8..] != next[8..]));

        let settings = NeuralSettings { schedule: Schedule::Alternating, width: 16, steps: 1,
                                       epochs: 1, supervision: &[1], learning_rate: 0.003 };
        let mut tape = Tape::new(&graph, 16, 1);
        let mut grad = vec![0.0; network.parameters.len()];
        accumulate_graph(&graph, true, &network, &settings, &mut tape, &mut grad);
        let bias = network.layout().head.bias_start();
        assert_eq!(grad[bias], -0.5);
        assert!(grad[..bias].iter().all(|&g| g == 0.0));
    }

    pub(super) fn central_difference_matches_both_schedules() {
        let graph = example();
        for schedule in [Schedule::Alternating, Schedule::Synchronous, Schedule::SingleForward] {
            let (steps, supervision): (_, &'static [usize]) = if schedule == Schedule::SingleForward {
                (1, &[1])
            } else {
                (12, &[4, 8, 12])
            };
            let settings = NeuralSettings { schedule, width: 16, steps, epochs: 1,
                                           supervision, learning_rate: 0.003 };
            let mut network = initialize(16, 11);
            let mut tape = Tape::new(&graph, 16, steps);
            let mut gradients = vec![0.0; network.parameters.len()];
            accumulate_graph(&graph, true, &network, &settings, &mut tape, &mut gradients);
            let layout = network.layout();
            let points = [layout.encoder.start + 3, layout.encoder.bias_start(),
                          layout.hidden.start + 2, layout.hidden.start + 16 * 16 + 4,
                          layout.hidden.start + 32 * 16 + 1, layout.hidden.bias_start() + 5,
                          layout.proposal.start + 3, layout.proposal.start + 13, layout.head.start + 1,
                          layout.head.bias_start()];
            let evaluate = |network: &Network| {
                let mut tape = Tape::new(&graph, 16, steps);
                tape.forward(&graph, network, schedule, steps);
                supervision.iter().map(|&step| bce(tape.logit(&graph, network, step), 1.0)).sum::<f32>()
                    / supervision.len() as f32
            };
            for index in points {
                let orig = network.parameters[index];
                let delta = 0.001;
                network.parameters[index] = orig + delta;
                let plus = evaluate(&network);
                network.parameters[index] = orig - delta;
                let minus = evaluate(&network);
                network.parameters[index] = orig;
                let expected = (plus - minus) / (2.0 * delta);
                let found = gradients[index];
                assert!((expected - found).abs() < 0.0015 + 0.015 * found.abs(),
                        "{schedule:?}, parameter {index}: finite difference {expected}, gradient {found}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn deterministic_one_step_and_held_answer() {
        super::checks::deterministic_one_step_and_held_answer();
    }

    #[test]
    fn central_difference_matches_both_schedules() {
        super::checks::central_difference_matches_both_schedules();
    }
}
