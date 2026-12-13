use serde::{Deserialize, Serialize};
use std::path::Path;
use violet_x15::{Graph, Result, Rng, read_json};

pub const MAX_WIDTH: usize = 32;
pub const PRIMARY_STEPS: usize = 12;
pub const MAX_VERTICES: usize = 24;
pub const RANDOM_SEED: u64 = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Schedule {
    Alternating,
    Synchronous,
    SingleForward,
}

impl Schedule {
    pub fn write_range(self, step: usize, width: usize) -> std::ops::Range<usize> {
        match self {
            Self::Alternating if step % 4 == 0 => width / 2..width,
            Self::Alternating => 0..width / 2,
            Self::Synchronous | Self::SingleForward => 0..width,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModelFile {
    pub schema: u32,
    pub model: Model,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Model {
    Neural { schedule: Schedule, steps: usize, network: Network },
    Logistic { mean: [f32; 7], scale: [f32; 7], weights: [f32; 7], bias: f32 },
    Bfs,
    Majority,
    Random { seed: u64 },
}

impl ModelFile {
    pub fn load(path: &Path) -> Result<Self> {
        let artifact: Self = read_json(path)?;
        if artifact.schema != 1 {
            return Err("unsupported model schema".into());
        }
        match &artifact.model {
            Model::Neural { schedule, steps, network } => {
                if !matches!(network.width, 16 | 32)
                    || network.parameters.len() != network.layout().count
                    || network.parameters.iter().any(|x| !x.is_finite())
                    || (*schedule == Schedule::SingleForward && *steps != 1)
                    || (*schedule != Schedule::SingleForward && !matches!(*steps, 1 | 4 | 8 | PRIMARY_STEPS)) {
                    return Err("invalid neural model dimensions or parameters".into());
                }
            }
            Model::Logistic { mean, scale, weights, bias } => {
                if mean.iter().chain(scale).chain(weights).any(|x| !x.is_finite())
                    || scale.iter().any(|&x| x <= 0.0) || !bias.is_finite() {
                    return Err("invalid logistic parameters".into());
                }
            }
            Model::Random { seed } if *seed != RANDOM_SEED => {
                return Err("invalid random control seed".into());
            }
            _ => {}
        }
        Ok(artifact)
    }
}

#[derive(Clone, Copy)]
pub struct Affine {
    pub start: usize,
    pub inputs: usize,
    pub outputs: usize,
}

impl Affine {
    pub fn bias_start(self) -> usize {
        self.start + self.inputs * self.outputs
    }

    fn end(self) -> usize {
        self.bias_start() + self.outputs
    }

    pub fn forward(self, params: &[f32], input: &[f32], output: &mut [f32]) {
        debug_assert_eq!(input.len(), self.inputs);
        debug_assert_eq!(output.len(), self.outputs);
        output.copy_from_slice(&params[self.bias_start()..self.end()]);
        let weights = &params[self.start..self.bias_start()];
        for (&input_value, row) in input.iter().zip(weights.chunks_exact(self.outputs)) {
            for (value, &weight) in output.iter_mut().zip(row) {
                *value += input_value * weight;
            }
        }
    }
}

pub struct Layout {
    pub encoder: Affine,
    pub hidden: Affine,
    pub proposal: Affine,
    pub head: Affine,
    pub count: usize,
}

impl Layout {
    pub fn new(width: usize) -> Self {
        let encoder = Affine { start: 0, inputs: 3, outputs: width };
        let hidden = Affine { start: encoder.end(), inputs: 3 * width, outputs: width };
        let proposal = Affine { start: hidden.end(), inputs: width, outputs: width };
        let head = Affine { start: proposal.end(), inputs: width / 2, outputs: 1 };
        Self { encoder, hidden, proposal, head, count: head.end() }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Network {
    pub width: usize,
    pub parameters: Vec<f32>,
}

impl Network {
    pub fn layout(&self) -> Layout {
        Layout::new(self.width)
    }
}

pub fn node_input(graph: &Graph, vertex: usize) -> [f32; 3] {
    [1.0, u8::from(vertex == graph.source).into(), u8::from(vertex == graph.target).into()]
}

pub struct Tape {
    pub encoding: Vec<f32>,
    pub incoming: Vec<f32>,
    pub hidden: Vec<f32>,
    pub states: Vec<f32>,
    pub widths: (usize, usize),
}

impl Tape {
    pub fn new(graph: &Graph, width: usize, steps: usize) -> Self {
        let plane = graph.vertices * width;
        Self {
            encoding: vec![0.0; plane], incoming: vec![0.0; steps * plane],
            hidden: vec![0.0; steps * plane], states: vec![0.0; (steps + 1) * plane],
            widths: (width, plane),
        }
    }

    pub fn forward(&mut self, graph: &Graph, network: &Network, schedule: Schedule, steps: usize) {
        let (width, plane) = self.widths;
        let params = &network.parameters;
        let layout = network.layout();
        for (node, row) in self.encoding.chunks_exact_mut(width).enumerate() {
            layout.encoder.forward(params, &node_input(graph, node), row);
        }
        for step in 1..=steps {
            let offset = (step - 1) * plane;
            let (past, future) = self.states.split_at_mut(step * plane);
            let previous_state = &past[offset..];
            let next_state = &mut future[..plane];
            let incoming = &mut self.incoming[offset..offset + plane];
            let hidden = &mut self.hidden[offset..offset + plane];
            incoming.fill(0.0);
            for &[u, v] in &graph.edges {
                for lane in 0..width {
                    let source = u * width + lane;
                    incoming[v * width + lane] += self.encoding[source] + previous_state[source];
                }
            }

            let mut input = [0.0; 3 * MAX_WIDTH];
            let mut proposal = [0.0; MAX_WIDTH];
            let updated = schedule.write_range(step, width);
            next_state.copy_from_slice(previous_state);
            for node in 0..graph.vertices {
                let start = node * width;
                let end = start + width;
                input[..width].copy_from_slice(&previous_state[start..end]);
                input[width..2 * width].copy_from_slice(&self.encoding[start..end]);
                input[2 * width..3 * width].copy_from_slice(&incoming[start..end]);
                let hidden_row = &mut hidden[start..end];
                layout.hidden.forward(params, &input[..3 * width], hidden_row);
                for value in &mut *hidden_row {
                    *value = value.tanh();
                }
                layout.proposal.forward(params, hidden_row, &mut proposal[..width]);
                next_state[start + updated.start..start + updated.end]
                    .copy_from_slice(&proposal[updated.clone()]);
            }
        }
    }

    pub fn answer(&self, target: usize, step: usize) -> &[f32] {
        let (width, plane) = self.widths;
        let end = step * plane + (target + 1) * width;
        &self.states[end - width / 2..end]
    }

    pub fn logit(&self, graph: &Graph, network: &Network, step: usize) -> f32 {
        let mut logit = [0.0];
        network.layout().head.forward(&network.parameters, self.answer(graph.target, step), &mut logit);
        logit[0]
    }
}

pub fn logistic_features(graph: &Graph) -> [f32; 7] {
    let n = graph.vertices;
    let mut values = [n as f32, graph.edges.len() as f32 / (n * (n - 1)).max(1) as f32,
                      0.0, 0.0, 0.0, 0.0, 0.0];
    for &[u, v] in &graph.edges {
        values[2] += f32::from(u8::from(v == graph.source));
        values[3] += f32::from(u8::from(u == graph.source));
        values[4] += f32::from(u8::from(v == graph.target));
        values[5] += f32::from(u8::from(u == graph.target));
        values[6] += f32::from(u8::from(u == graph.source && v == graph.target));
    }
    values
}

pub fn exact_bfs(graph: &Graph) -> bool {
    let mut adjacency = [0u32; MAX_VERTICES];
    for &[u, v] in &graph.edges {
        adjacency[u] |= 1 << v;
    }
    let target = 1 << graph.target;
    let mut frontier = 1u32 << graph.source;
    let mut visited = 0;
    while frontier != 0 {
        if frontier & target != 0 {
            return true;
        }
        visited |= frontier;
        let mut next = 0;
        while frontier != 0 {
            let vertex = frontier.trailing_zeros() as usize;
            frontier &= frontier - 1;
            next |= adjacency[vertex];
        }
        frontier = next & !visited;
    }
    false
}

pub fn predict(graph: &Graph, model: &Model) -> Result<bool> {
    if graph.vertices > MAX_VERTICES {
        return Err("graph outside registered vertex capacity".into());
    }
    graph.validate()?;
    match model {
        Model::Neural { schedule, steps, network } => {
            let mut tape = Tape::new(graph, network.width, *steps);
            tape.forward(graph, network, *schedule, *steps);
            let logit = tape.logit(graph, network, *steps);
            if !logit.is_finite() {
                return Err("nonfinite candidate logit".into());
            }
            Ok(logit > 0.0)
        }
        Model::Logistic { mean, scale, weights, bias } => {
            let features = logistic_features(graph);
            let mut logit = *bias;
            for i in 0..features.len() {
                logit += weights[i] * ((features[i] - mean[i]) / scale[i]);
            }
            Ok(logit > 0.0)
        }
        Model::Bfs => Ok(exact_bfs(graph)),
        Model::Majority => Ok(false),
        Model::Random { seed } => {
            let mix = |state: u64, value: usize| Rng::new(state ^ value as u64).next_u64();
            let mut state = mix(mix(mix(*seed, graph.vertices), graph.source), graph.target);
            for &[u, v] in &graph.edges {
                state = mix(state, u * MAX_VERTICES + v);
            }
            Ok(state & 1 != 0)
        }
    }
}
