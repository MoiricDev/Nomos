use crate::network::{Weights, one_hot};
use crate::{ACTIONS, Config, MAX_HORIZON, OBSERVATIONS, Result, World};
use candle_core::{Device, Tensor};
use candle_nn::{AdamW, Linear, Module, Optimizer, ParamsAdamW, ops::softmax};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

mod schedules;

const FEATURES: usize = 4 + 2 * OBSERVATIONS + 2 * MAX_HORIZON * (ACTIONS + 1) + MAX_HORIZON;
const WIDTH: usize = 24;
const MASK: usize = ACTIONS;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Arm {
    Grammar,
    Autoregressive,
    Masked,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workload {
    arm: Arm,
    train: Vec<Example>,
    queries: Vec<Query>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Example {
    input: Input,
    program: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    id: String,
    input: Input,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    world: World,
    start: usize,
    goal: usize,
    template: Vec<Option<usize>>,
}

impl Input {
    fn check(&self) -> Result<()> {
        self.world.check()?;
        self.world.check_observations(&[self.start, self.goal])?;
        if self.template.is_empty()
            || self.template.len() > MAX_HORIZON
            || !self.template.iter().any(Option::is_none)
            || self.template.iter().filter(|t| t.is_none()).count() > 3
            || self.template.iter().flatten().any(|&a| a >= ACTIONS)
        {
            return Err("invalid edit template".into());
        }
        Ok(())
    }

    fn features(&self, working: &[Option<usize>], position: usize, arm: Arm) -> Vec<f32> {
        let mut result = Vec::with_capacity(FEATURES);
        result.extend(self.world.context());
        result.extend(one_hot::<OBSERVATIONS>(self.start));
        result.extend(one_hot::<OBSERVATIONS>(self.goal));
        for (working_context, template) in [(false, &self.template[..]), (true, working)] {
            for index in 0..MAX_HORIZON {
                if template.len() <= index {
                    result.extend([0.; ACTIONS + 1]);
                    continue;
                }
                let action = if working_context && arm == Arm::Autoregressive && index >= position {
                    MASK
                } else {
                    template[index].unwrap_or(MASK)
                };
                result.extend(one_hot::<{ ACTIONS + 1 }>(action));
            }
        }
        result.extend(one_hot::<MAX_HORIZON>(position));
        result
    }
}

fn validate(workload: &Workload) -> Result<()> {
    if workload.train.is_empty()
        || workload.train.len() > 4096
        || workload.queries.is_empty()
        || workload.queries.len() > 2048
    {
        return Err("editing batch size is out of bounds".into());
    }
    for example in &workload.train {
        example.input.check()?;
        example.input.world.check_actions(&example.program)?;
        if example.program.len() != example.input.template.len()
            || example
                .program
                .iter()
                .zip(&example.input.template)
                .any(|(&a, b)| b.is_some_and(|b| a != b))
        {
            return Err("training program changes an immutable token or length".into());
        }
    }
    let mut identifiers = BTreeSet::new();
    for query in &workload.queries {
        query.input.check()?;
        if query.id.is_empty() || query.id.len() > 128 || !identifiers.insert(&query.id) {
            return Err("invalid editing query ID".into());
        }
    }
    Ok(())
}

type Program = Vec<usize>;
type ProgramCounts = BTreeMap<Program, u32>;
type ExactKey = (usize, usize, usize, usize);
type EndpointKey = (usize, usize, usize);
type GrammarKey = (usize, usize);

fn matches(input: &Input, program: &[usize]) -> bool {
    program.len() == input.template.len()
        && program
            .iter()
            .zip(&input.template)
            .all(|(&a, b)| b.is_none_or(|b| a == b))
}

#[derive(Default)]
struct Grammar {
    exact: BTreeMap<ExactKey, ProgramCounts>,
    endpoints: BTreeMap<EndpointKey, ProgramCounts>,
    length: BTreeMap<GrammarKey, ProgramCounts>,
    actions: [[u32; ACTIONS]; 3],
}

impl Grammar {
    fn fit(train: &[Example]) -> Self {
        let mut grammar = Self::default();
        for example in train {
            let input = &example.input;
            let World {
                mechanism,
                capacity,
            } = input.world;
            let program = &example.program;
            *grammar
                .exact
                .entry((mechanism, capacity, input.start, input.goal))
                .or_default()
                .entry(program.clone())
                .or_default() += 1;
            *grammar
                .endpoints
                .entry((mechanism, input.start, input.goal))
                .or_default()
                .entry(program.clone())
                .or_default() += 1;
            *grammar
                .length
                .entry((mechanism, program.len()))
                .or_default()
                .entry(program.clone())
                .or_default() += 1;
            for &action in program {
                grammar.actions[mechanism][action] += 1;
            }
        }
        grammar
    }

    fn repair(&self, input: &Input) -> Program {
        let World {
            mechanism,
            capacity,
        } = input.world;
        let levels = [
            self.exact
                .get(&(mechanism, capacity, input.start, input.goal)),
            self.endpoints.get(&(mechanism, input.start, input.goal)),
            self.length.get(&(mechanism, input.template.len())),
        ];
        for candidates in levels.into_iter().flatten() {
            if let Some((program, _)) = candidates
                .iter()
                .filter(|(p, _)| matches(input, p))
                .max_by(|left, right| left.1.cmp(right.1).then_with(|| right.0.cmp(left.0)))
            {
                return program.clone();
            }
        }
        let fallback = self.actions[mechanism]
            .iter()
            .enumerate()
            .max_by_key(|(index, count)| (**count, std::cmp::Reverse(*index)))
            .unwrap()
            .0;
        input
            .template
            .iter()
            .map(|a| a.unwrap_or(fallback))
            .collect()
    }
}

struct Editor {
    hidden: Linear,
    output: Linear,
}

impl Editor {
    fn new(weights: &mut Weights, device: &Device) -> Result<Self> {
        Ok(Self {
            hidden: weights.linear(FEATURES, WIDTH, device)?,
            output: weights.linear(WIDTH, ACTIONS, device)?,
        })
    }

    fn forward(&self, rows: Vec<f32>, size: usize, device: &Device) -> Result<Tensor> {
        let input = Tensor::from_vec(rows, (size, FEATURES), device)?;
        Ok(self.output.forward(&self.hidden.forward(&input)?.tanh()?)?)
    }

    fn repair(&self, input: &Input, arm: Arm, device: &Device) -> Result<Program> {
        let mut working = input.template.clone();
        let mut remaining: Vec<_> = working
            .iter()
            .enumerate()
            .filter_map(|(index, value)| value.is_none().then_some(index))
            .collect();
        while !remaining.is_empty() {
            let evaluated = if arm == Arm::Autoregressive {
                &remaining[..1]
            } else {
                &remaining[..]
            };
            let features = evaluated
                .iter()
                .flat_map(|&index| input.features(&working, index, arm))
                .collect();
            let scores =
                softmax(&self.forward(features, evaluated.len(), device)?, 1)?.to_vec2::<f32>()?;
            let mut best = (f32::NEG_INFINITY, 0, 0);
            for (index, row) in scores.iter().enumerate() {
                for (action, &score) in row.iter().enumerate() {
                    if !score.is_finite() {
                        return Err("editing returned a nonfinite score".into());
                    }
                    if score > best.0 {
                        best = (score, index, action);
                    }
                }
            }
            let position = remaining.remove(best.1);
            working[position] = Some(best.2);
        }
        Ok(working.into_iter().map(Option::unwrap).collect())
    }
}

fn examples(train: &[Example], arm: Arm, weights: &mut Weights) -> Vec<(Vec<f32>, u32)> {
    let mut rows = Vec::new();
    for e in train {
        let mut working = e.input.template.clone();
        let mut slots: Vec<_> = working
            .iter()
            .enumerate()
            .filter_map(|(index, value)| value.is_none().then_some(index))
            .collect();
        if arm == Arm::Masked {
            for position in (1..slots.len()).rev() {
                let index = (weights.next() % (position as u64 + 1)) as usize;
                slots.swap(position, index);
            }
        }
        for slot in slots {
            rows.push((
                e.input.features(&working, slot, arm),
                e.program[slot] as u32,
            ));
            working[slot] = Some(e.program[slot]);
        }
    }
    rows
}

pub fn evaluate(
    workload: &Workload,
    config: &Config,
    device: &Device,
    compare_release_schedules: bool,
) -> Result<Value> {
    validate(workload)?;
    if compare_release_schedules && workload.arm != Arm::Masked {
        return Err("release schedules require a masked editing configuration".into());
    }
    let start = Instant::now();
    let mut parameter_count = 0;
    let mut training_updates = 0;
    let (grammar, editor) = if workload.arm == Arm::Grammar {
        (Some(Grammar::fit(&workload.train)), None)
    } else {
        let mut weights = Weights::new(config.seed);
        let editor = Editor::new(&mut weights, device)?;
        let mut train = examples(&workload.train, workload.arm, &mut weights);
        for position in (1..train.len()).rev() {
            let swap = (weights.next() % (position as u64 + 1)) as usize;
            train.swap(position, swap);
        }
        let (vars, count) = weights.into_vars();
        parameter_count = count;
        let mut optimizer = AdamW::new(
            vars,
            ParamsAdamW {
                lr: 0.003,
                ..Default::default()
            },
        )?;
        for _ in 0..config.epochs {
            for batch in train.chunks(config.batch_size) {
                let features = batch
                    .iter()
                    .flat_map(|(values, _)| values.iter().copied())
                    .collect();
                let labels: Vec<_> = batch.iter().map(|(_, label)| *label).collect();
                let logits = editor.forward(features, batch.len(), device)?;
                let target = Tensor::from_vec(labels, batch.len(), device)?;
                optimizer.backward_step(&candle_nn::loss::cross_entropy(&logits, &target)?)?;
                training_updates += 1;
            }
        }
        (None, Some(editor))
    };
    device.synchronize()?;
    let training_ns = start.elapsed().as_nanos() as u64;
    if compare_release_schedules {
        let editor = editor.as_ref().unwrap();
        let tensors = [&editor.hidden, &editor.output]
            .into_iter()
            .flat_map(|layer| [Some(layer.weight()), layer.bias()])
            .flatten()
            .map(|tensor| tensor.flatten_all()?.to_vec1::<f32>())
            .collect::<candle_core::Result<Vec<_>>>()?;
        let arms = schedules::compare(editor, &workload.queries, config, device)?;
        return Ok(json!({
            "study": "editing", "arm": "release_schedules", "parameter_count": parameter_count,
            "training_updates": training_updates, "training_ns": training_ns,
            "checkpoint": tensors, "arms": arms,
        }));
    }
    let mut predictions = Vec::with_capacity(workload.queries.len());
    for query in &workload.queries {
        let start = Instant::now();
        let program = match (&grammar, &editor) {
            (Some(grammar), None) => grammar.repair(&query.input),
            (None, Some(editor)) => editor.repair(&query.input, workload.arm, device)?,
            _ => unreachable!(),
        };
        predictions.push(json!({"id": query.id, "program": program, "elapsed_ns": start.elapsed().as_nanos() as u64}));
    }
    let arm = match workload.arm {
        Arm::Grammar => "grammar",
        Arm::Autoregressive => "autoregressive",
        Arm::Masked => "masked",
    };
    Ok(
        json!({"study": "editing", "arm": arm, "parameter_count": parameter_count,
        "training_updates": training_updates, "training_ns": training_ns, "predictions": predictions}),
    )
}
