use crate::network::{Weights, one_hot};
use crate::{ACTIONS, Config, OBSERVATIONS, Result, World};
use candle_core::{DType, Device, Tensor};
use candle_nn::{AdamW, Linear, Module, Optimizer, ParamsAdamW, ops::softmax};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const FEATURE_WIDTH: usize = OBSERVATIONS + ACTIONS + 4;
const WIDTH: usize = 16;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Arm {
    Tabular,
    Recurrent,
    Latent,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workload {
    arm: Arm,
    train: Vec<Trace>,
    queries: Vec<Query>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trace {
    world: World,
    actions: Vec<usize>,
    observations: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    id: String,
    world: World,
    history: Vec<usize>,
    history_actions: Vec<usize>,
    goal: usize,
    programs: Vec<Vec<usize>>,
    #[serde(default)]
    shortlist: Vec<usize>,
}

fn validate(workload: &Workload, compare_shortlist: bool) -> Result<()> {
    if workload.train.is_empty()
        || workload.train.len() > 4096
        || workload.queries.is_empty()
        || workload.queries.len() > 2048
    {
        return Err("planning batch size is out of bounds".into());
    }
    for trace in &workload.train {
        trace.world.check()?;
        trace.world.check_actions(&trace.actions)?;
        trace.world.check_observations(&trace.observations)?;
        if trace.actions.len() != 2 || trace.observations.len() != 3 {
            return Err("training requires two public transitions per trace".into());
        }
    }
    let mut identifiers = BTreeSet::new();
    for query in &workload.queries {
        query.world.check()?;
        query.world.check_observations(&query.history)?;
        query.world.check_observations(&[query.goal])?;
        if query.history.len() != query.history_actions.len() + 1
            || query.history_actions.len() > 2
            || query.history_actions.iter().any(|&a| a >= ACTIONS)
            || query.programs.is_empty()
            || query.programs.len() > 32
            || query.id.is_empty()
            || query.id.len() > 128
            || !identifiers.insert(&query.id)
        {
            return Err("invalid planning query".into());
        }
        let horizon = query.programs[0].len();
        if compare_shortlist {
            if ![2, 8].contains(&horizon)
                || query.programs.len() != 9
                || ![1, 2].contains(&query.shortlist.len())
                || query
                    .shortlist
                    .iter()
                    .any(|&index| index >= query.programs.len())
                || query.shortlist.windows(2).any(|pair| pair[0] >= pair[1])
            {
                return Err("invalid exhaustive two-blank repair or shortlist".into());
            }
        } else if ![1, 3, 5, 10].contains(&horizon) || !query.shortlist.is_empty() {
            return Err("unregistered planning horizon".into());
        }
        for actions in &query.programs {
            query.world.check_actions(actions)?;
            if actions.len() != horizon {
                return Err("mixed horizons in a planning query".into());
            }
        }
    }
    Ok(())
}

type Counts = [u64; OBSERVATIONS];
type RichKey = (usize, usize, usize, usize, usize, usize);
type SimpleKey = (usize, usize, usize, usize);
type TransferKey = (usize, usize, usize);

#[derive(Default)]
struct Table {
    rich: BTreeMap<RichKey, Counts>,
    simple: BTreeMap<SimpleKey, Counts>,
    transfer: BTreeMap<TransferKey, Counts>,
}

impl Table {
    fn fit(traces: &[Trace]) -> Self {
        let mut table = Self::default();
        for t in traces {
            let World {
                mechanism,
                capacity,
            } = t.world;
            for (step, &action) in t.actions.iter().enumerate() {
                let current = t.observations[step];
                let target = t.observations[step + 1];
                if step > 0 {
                    table
                        .rich
                        .entry((
                            mechanism,
                            capacity,
                            t.observations[step - 1],
                            t.actions[step - 1],
                            current,
                            action,
                        ))
                        .or_default()[target] += 1;
                }
                table
                    .simple
                    .entry((mechanism, capacity, current, action))
                    .or_default()[target] += 1;
                table
                    .transfer
                    .entry((mechanism, current, action))
                    .or_default()[target] += 1;
            }
        }
        table
    }

    fn terminal(&self, query: &Query, program: &[usize]) -> f64 {
        let World {
            mechanism,
            capacity,
        } = query.world;
        let current = *query.history.last().unwrap();
        let previous = query
            .history_actions
            .last()
            .map(|&a| (query.history[query.history.len() - 2], a));
        let mut distribution = BTreeMap::from([((previous, current), 1.)]);
        for &action in program {
            let mut next = BTreeMap::new();
            for ((previous, current), probability) in distribution {
                let counts = previous
                    .and_then(|(o, a)| self.rich.get(&(mechanism, capacity, o, a, current, action)))
                    .or_else(|| self.simple.get(&(mechanism, capacity, current, action)))
                    .or_else(|| self.transfer.get(&(mechanism, current, action)));
                let total = counts.map_or(0, |ans| ans[..=capacity].iter().sum::<u64>());
                if let Some(counts) = counts.filter(|_| total > 0) {
                    for (obs, &count) in counts[..=capacity]
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| **n > 0)
                    {
                        *next.entry((Some((current, action)), obs)).or_default() +=
                            probability * (count as f64 / total as f64);
                    }
                } else {
                    *next.entry((Some((current, action)), current)).or_default() += probability;
                }
            }
            distribution = next;
        }
        distribution
            .into_iter()
            .filter(|((_, value), _)| *value == query.goal)
            .map(|(_, p)| p)
            .sum()
    }
}

struct Model {
    encoder: Linear,
    gates: Linear,
    update: Linear,
    head: Linear,
}

impl Model {
    fn new(weights: &mut Weights, device: &Device) -> Result<Self> {
        Ok(Self {
            encoder: weights.linear(OBSERVATIONS + 4, WIDTH, device)?,
            gates: weights.linear(WIDTH + FEATURE_WIDTH, 2 * WIDTH, device)?,
            update: weights.linear(WIDTH + FEATURE_WIDTH, WIDTH, device)?,
            head: weights.linear(WIDTH, OBSERVATIONS, device)?,
        })
    }

    fn encode(&self, context: &Tensor, observation: &Tensor) -> Result<Tensor> {
        Ok(self
            .encoder
            .forward(&Tensor::cat(&[context, observation], 1)?)?
            .tanh()?)
    }

    fn step(&self, state: &Tensor, input: &Tensor) -> Result<Tensor> {
        let gates =
            candle_nn::ops::sigmoid(&self.gates.forward(&Tensor::cat(&[state, input], 1)?)?)?;
        let keep = gates.narrow(1, 0, WIDTH)?;
        let reset = gates.narrow(1, WIDTH, WIDTH)?;
        let new = self
            .update
            .forward(&Tensor::cat(&[&state.mul(&reset)?, input], 1)?)?
            .tanh()?;
        Ok(state.mul(&keep)?.add(&new.mul(&keep.affine(-1., 1.)?)?)?)
    }

    fn context(
        worlds: impl Iterator<Item = World>,
        size: usize,
        device: &Device,
    ) -> Result<Tensor> {
        let flat: Vec<_> = worlds.flat_map(World::context).collect();
        Ok(Tensor::from_vec(flat, (size, 4), device)?)
    }

    fn observations(
        values: impl Iterator<Item = usize>,
        size: usize,
        device: &Device,
    ) -> Result<Tensor> {
        let flat: Vec<_> = values.flat_map(one_hot::<OBSERVATIONS>).collect();
        Ok(Tensor::from_vec(flat, (size, OBSERVATIONS), device)?)
    }

    fn actions(
        values: impl Iterator<Item = usize>,
        size: usize,
        device: &Device,
    ) -> Result<Tensor> {
        let flat: Vec<_> = values.flat_map(one_hot::<ACTIONS>).collect();
        Ok(Tensor::from_vec(flat, (size, ACTIONS), device)?)
    }

    fn train_batch(&self, batch: &[&Trace], latent: bool, device: &Device) -> Result<Tensor> {
        let size = batch.len();
        let context = Self::context(batch.iter().map(|t| t.world), size, device)?;
        let first = Self::observations(batch.iter().map(|t| t.observations[0]), size, device)?;
        let mut state = self.encode(&context, &first)?;
        let mut obs = first;
        let mut loss = Tensor::zeros((), DType::F32, device)?;
        for step in 0..2 {
            let actions = Self::actions(batch.iter().map(|t| t.actions[step]), size, device)?;
            if latent && step == 0 {
                let input = self.head.forward(&state)?;
                let values: Vec<_> = batch.iter().map(|t| t.observations[step] as u32).collect();
                loss = loss.add(
                    &candle_nn::loss::cross_entropy(
                        &input,
                        &Tensor::from_vec(values, size, device)?,
                    )?
                    .affine(0.5, 0.)?,
                )?;
            }
            state = self.step(&state, &Tensor::cat(&[&context, &obs, &actions], 1)?)?;
            let logits = self.head.forward(&state)?;
            let values: Vec<_> = batch
                .iter()
                .map(|t| t.observations[step + 1] as u32)
                .collect();
            loss = loss.add(&candle_nn::loss::cross_entropy(
                &logits,
                &Tensor::from_vec(values, size, device)?,
            )?)?;
            if latent {
                let target_obs = Self::observations(
                    batch.iter().map(|t| t.observations[step + 1]),
                    size,
                    device,
                )?;
                let target = self.encode(&context, &target_obs)?;
                let target_scores = self.head.forward(&target)?;
                let target_labels: Vec<_> = batch
                    .iter()
                    .map(|t| t.observations[step + 1] as u32)
                    .collect();
                let reconstruction = candle_nn::loss::cross_entropy(
                    &target_scores,
                    &Tensor::from_vec(target_labels, size, device)?,
                )?;
                loss = loss
                    .add(
                        &state
                            .sub(&target.detach())?
                            .sqr()?
                            .mean_all()?
                            .affine(0.5, 0.)?,
                    )?
                    .add(&reconstruction.affine(0.5, 0.)?)?;
            }
            obs = softmax(&logits, 1)?;
        }
        Ok(loss)
    }

    fn terminal(&self, query: &Query, device: &Device) -> Result<Vec<f64>> {
        let size = query.programs.len();
        let context = Self::context(std::iter::repeat_n(query.world, size), size, device)?;
        let public = |value| Self::observations(std::iter::repeat_n(value, size), size, device);
        let mut observation = public(query.history[0])?;
        let mut state = self.encode(&context, &observation)?.detach();
        for (step, &action) in query.history_actions.iter().enumerate() {
            let action = Self::actions(std::iter::repeat_n(action, size), size, device)?;
            state = self
                .step(&state, &Tensor::cat(&[&context, &observation, &action], 1)?)?
                .detach();
            observation = public(query.history[step + 1])?;
        }
        for step in 0..query.programs[0].len() {
            let action = Self::actions(query.programs.iter().map(|p| p[step]), size, device)?;
            state = self
                .step(&state, &Tensor::cat(&[&context, &observation, &action], 1)?)?
                .detach();
            observation = softmax(&self.head.forward(&state)?, 1)?.detach();
        }
        let valid = observation.narrow(1, 0, query.world.capacity + 1)?;
        let total = valid.sum_keepdim(1)?;
        let normalized = valid.broadcast_div(&total)?;
        let scores = normalized
            .narrow(1, query.goal, 1)?
            .squeeze(1)?
            .to_vec1::<f32>()?;
        Ok(scores.into_iter().map(f64::from).collect())
    }
}

fn winner(scores: &[f64]) -> Result<usize> {
    let mut best = 0;
    for (index, &score) in scores.iter().enumerate() {
        if !score.is_finite() || !(0. ..=1.000001).contains(&score) {
            return Err("planning returned an invalid goal probability".into());
        }
        if score > scores[best] {
            best = index;
        }
    }
    Ok(best)
}

pub fn evaluate(
    workload: &Workload,
    config: &Config,
    device: &Device,
    compare_shortlist: bool,
) -> Result<Value> {
    validate(workload, compare_shortlist)?;
    let start = std::time::Instant::now();
    let mut parameter_count = 0;
    let mut training_updates = 0;
    let (table, model) = if workload.arm == Arm::Tabular {
        (Some(Table::fit(&workload.train)), None)
    } else {
        let mut weights = Weights::new(config.seed);
        let model = Model::new(&mut weights, device)?;
        let mut order: Vec<_> = workload.train.iter().collect();
        for position in (1..order.len()).rev() {
            let swap = (weights.next() % (position as u64 + 1)) as usize;
            order.swap(position, swap);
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
            for batch in order.chunks(config.batch_size) {
                let loss = model.train_batch(batch, workload.arm == Arm::Latent, device)?;
                optimizer.backward_step(&loss)?;
                training_updates += 1;
            }
        }
        (None, Some(model))
    };
    device.synchronize()?;
    let training_ns = start.elapsed().as_nanos() as u64;
    let mut predictions = Vec::with_capacity(workload.queries.len());
    let score = |query: &Query| -> Result<Vec<f64>> {
        Ok(match (&table, &model) {
            (Some(table), None) => query
                .programs
                .iter()
                .map(|p| table.terminal(query, p))
                .collect(),
            (None, Some(model)) => model.terminal(query, device)?,
            _ => unreachable!(),
        })
    };
    let evaluate_timed = |query: &Query, positions: Option<&[usize]>| -> Result<Value> {
        let start = std::time::Instant::now();
        let narrowed = positions.map(|positions| Query {
            id: query.id.clone(),
            world: query.world,
            history: query.history.clone(),
            history_actions: query.history_actions.clone(),
            goal: query.goal,
            programs: positions
                .iter()
                .map(|&i| query.programs[i].clone())
                .collect(),
            shortlist: Vec::new(),
        });
        let values = score(narrowed.as_ref().unwrap_or(query))?;
        let best = winner(&values)?;
        let elapsed_ns = start.elapsed().as_nanos() as u64;
        let choice = positions.map_or(best, |indices| indices[best]);
        Ok(json!({"id": query.id, "choice": choice, "scores": values, "elapsed_ns": elapsed_ns}))
    };
    if compare_shortlist {
        let first = &workload.queries[0];
        evaluate_timed(first, None)?;
        evaluate_timed(first, Some(&first.shortlist))?;
    }
    for (index, query) in workload.queries.iter().enumerate() {
        if !compare_shortlist {
            predictions.push(evaluate_timed(query, None)?);
            continue;
        }
        let positions = Some(query.shortlist.as_slice());
        let (full, shortlist) = if index % 2 == 0 {
            (
                evaluate_timed(query, None)?,
                evaluate_timed(query, positions)?,
            )
        } else {
            let shortlist = evaluate_timed(query, positions)?;
            (evaluate_timed(query, None)?, shortlist)
        };
        predictions.push(json!({"id": query.id, "full": full, "shortlist": shortlist}));
    }
    let arm = match workload.arm {
        Arm::Tabular => "tabular",
        Arm::Recurrent => "recurrent",
        Arm::Latent => "latent",
    };
    let study = if compare_shortlist {
        "repair_planning"
    } else {
        "planning"
    };
    Ok(
        json!({"study": study, "arm": arm, "parameter_count": parameter_count,
        "training_updates": training_updates, "training_ns": training_ns, "predictions": predictions}),
    )
}
