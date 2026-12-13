use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::error::Error;
use std::io::{self, Read, Write};

const LEVELS: usize = 4;
const ACTIONS: usize = 3;
const UNITS: usize = 12;
const HORIZON: usize = 3;
const MAX_TRAIN_ACTIONS: usize = 4;
const MAX_PROBE_ACTIONS: usize = 2;
const MAX_INPUT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TRAIN_ROWS: usize = 4096;
const MAX_PROBES: usize = 96;
const MAX_QUERIES: usize = 100_000;
const MAX_OPTIONS: usize = 27;

const INITIAL_SEED: u64 = 0x243f_6a88_85a3_08d3;
const SPLIT_SEED: u64 = 0x1319_8a2e_0370_7344;
const REFIT_SEED: u64 = 0xa409_3822_299f_31d0;
const PROBE_SEED: u64 = 0x082e_fa98_ec4e_6c89;
const BATCH_SIZE: usize = 64;
const SPLIT_EPOCHS: usize = 48;
const CHECKPOINT_EVERY: usize = 8;
const REFIT_EPOCHS: usize = 12;
const PROBE_EPOCHS: usize = 12;
const SPLIT_RATE: f64 = 0.004;
const REFIT_RATE: f64 = 0.002;
const PROBE_RATE: f64 = 0.001;
const WEIGHT_PENALTY: f64 = 0.0001;
const PROBE_PENALTY: f64 = 0.1;
const MAX_GRADIENT_NORM: f64 = 5.0;
const BETA1: f64 = 0.9;
const BETA2: f64 = 0.999;
const ADAM_EPSILON: f64 = 1e-8;
const VALIDATION_TAIL: usize = 2;

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Action {
    Raise,
    Reverse,
    Take,
}

#[derive(Deserialize)]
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
    energy: Option<&'a str>,
    autoregressive: Option<&'a str>,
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
                && self.observations.iter().all(|&level| level < LEVELS),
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
                && self.probes.len() <= MAX_PROBES
                && self.queries.len() <= MAX_QUERIES,
            "input trace or query count outside neural limits",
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
                    option.trace.validate(HORIZON)?;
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

type Hidden = [f64; UNITS];
type Emission = [f64; LEVELS];
const START: usize = 0;
const RECURRENT_WEIGHTS: usize = START + LEVELS * UNITS;
const RECURRENT_BIAS: usize = RECURRENT_WEIGHTS + UNITS * UNITS;
const ACTION_INPUT: usize = RECURRENT_BIAS + UNITS;
const LEVEL_INPUT: usize = ACTION_INPUT + ACTIONS * UNITS;
const EMISSION_WEIGHTS: usize = LEVEL_INPUT + LEVELS * UNITS;
const EMISSION_BIAS: usize = EMISSION_WEIGHTS + ACTIONS * LEVELS * UNITS;
const PARAMETER_COUNT: usize = EMISSION_BIAS + ACTIONS * LEVELS;

#[derive(Clone)]
struct Parameters([f64; PARAMETER_COUNT]);

#[derive(Clone, Copy)]
enum Objective {
    Energy,
    Autoregressive,
}

const OBJECTIVES: [Objective; 2] = [Objective::Energy, Objective::Autoregressive];
type Models = [Parameters; OBJECTIVES.len()];

impl Parameters {
    fn zero() -> Self {
        Self([0.0; PARAMETER_COUNT])
    }

    fn initial(seed: u64) -> Self {
        let mut rng = SplitMix64(seed);
        let mut parameters = Self::zero();
        for weight in &mut parameters.0 {
            *weight = 0.25 * (2.0 * rng.uniform() - 1.0);
        }
        parameters.0[RECURRENT_BIAS..ACTION_INPUT].fill(0.0);
        parameters.0[EMISSION_BIAS..].fill(0.0);
        parameters
    }

    fn reset(&self, level: usize) -> Hidden {
        let row = START + level * UNITS;
        std::array::from_fn(|unit| self.0[row + unit].tanh())
    }

    fn recurrent_base(&self, hidden: &Hidden, action: Action) -> Hidden {
        let action = ACTION_INPUT + action as usize * UNITS;
        std::array::from_fn(|unit| {
            let row = RECURRENT_WEIGHTS + unit * UNITS;
            self.0[RECURRENT_BIAS + unit] + self.0[action + unit] + self.dot(row, hidden)
        })
    }

    fn dot(&self, row: usize, hidden: &Hidden) -> f64 {
        self.0[row..row + UNITS]
            .iter()
            .zip(hidden)
            .map(|(&w, &h)| w * h)
            .sum()
    }

    fn observe(&self, base: &Hidden, level: usize) -> Hidden {
        let row = LEVEL_INPUT + level * UNITS;
        std::array::from_fn(|unit| (base[unit] + self.0[row + unit]).tanh())
    }

    fn step(&self, hidden: &Hidden, action: Action, level: usize) -> Hidden {
        self.observe(&self.recurrent_base(hidden, action), level)
    }

    fn emit(&self, hidden: &Hidden, action: Action) -> Emission {
        let row = action as usize * LEVELS;
        std::array::from_fn(|level| {
            let output = row + level;
            self.0[EMISSION_BIAS + output] + self.dot(EMISSION_WEIGHTS + output * UNITS, hidden)
        })
    }

    fn emission_backward(
        &self,
        hidden: &Hidden,
        action: Action,
        delta: &Emission,
        gradient: &mut Self,
        hidden_delta: &mut Hidden,
    ) {
        for (level, &derivative) in delta.iter().enumerate() {
            let output = action as usize * LEVELS + level;
            gradient.0[EMISSION_BIAS + output] += derivative;
            self.dot_backward(
                EMISSION_WEIGHTS + output * UNITS,
                hidden,
                derivative,
                gradient,
                hidden_delta,
            );
        }
    }

    fn dot_backward(
        &self,
        row: usize,
        hidden: &Hidden,
        derivative: f64,
        gradient: &mut Self,
        hidden_delta: &mut Hidden,
    ) {
        for (unit, delta) in hidden_delta.iter_mut().enumerate() {
            gradient.0[row + unit] += derivative * hidden[unit];
            *delta += derivative * self.0[row + unit];
        }
    }

    fn observation_backward(
        hidden: &Hidden,
        level: usize,
        hidden_delta: &Hidden,
        gradient: &mut Self,
        base_delta: &mut Hidden,
    ) {
        let row = LEVEL_INPUT + level * UNITS;
        for (unit, delta) in base_delta.iter_mut().enumerate() {
            let derivative = hidden_delta[unit] * (1.0 - hidden[unit] * hidden[unit]);
            gradient.0[row + unit] += derivative;
            *delta += derivative;
        }
    }

    fn recurrent_backward(
        &self,
        from: &Hidden,
        action: Action,
        delta: &Hidden,
        gradient: &mut Self,
        from_delta: &mut Hidden,
    ) {
        let action = ACTION_INPUT + action as usize * UNITS;
        for (unit, &derivative) in delta.iter().enumerate() {
            gradient.0[RECURRENT_BIAS + unit] += derivative;
            gradient.0[action + unit] += derivative;
            self.dot_backward(
                RECURRENT_WEIGHTS + unit * UNITS,
                from,
                derivative,
                gradient,
                from_delta,
            );
        }
    }

    fn step_backward(
        &self,
        from: &Hidden,
        to: &Hidden,
        action: Action,
        level: usize,
        to_delta: &Hidden,
        gradient: &mut Self,
    ) -> Hidden {
        let mut base_delta = [0.0; UNITS];
        let mut from_delta = [0.0; UNITS];
        Self::observation_backward(to, level, to_delta, gradient, &mut base_delta);
        self.recurrent_backward(from, action, &base_delta, gradient, &mut from_delta);
        from_delta
    }
}

fn log_partition(scores: &Emission) -> (f64, Emission) {
    let max = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let weights = scores.map(|score| (score - max).exp());
    let total = weights.iter().sum::<f64>();
    (max + total.ln(), weights.map(|weight| weight / total))
}

const LAYER_OFFSETS: [usize; HORIZON + 1] = [0, 1, 5, 21];
const TREE_NODES: usize = LAYER_OFFSETS[HORIZON];

fn children(node: usize) -> usize {
    node * LEVELS + 1
}

struct EnergyTree {
    hidden: [Hidden; TREE_NODES],
    logits: [Emission; TREE_NODES],
    partition: [f64; TREE_NODES],
    conditional: [Emission; TREE_NODES],
}

impl EnergyTree {
    fn build(model: &Parameters, initial: Hidden, actions: &[Action]) -> Self {
        let mut tree = Self {
            hidden: [[0.0; UNITS]; TREE_NODES],
            logits: [[0.0; LEVELS]; TREE_NODES],
            partition: [0.0; TREE_NODES],
            conditional: [[0.0; LEVELS]; TREE_NODES],
        };
        tree.hidden[0] = initial;
        for (depth, &action) in actions.iter().enumerate() {
            for node in LAYER_OFFSETS[depth]..LAYER_OFFSETS[depth + 1] {
                tree.logits[node] = model.emit(&tree.hidden[node], action);
                if depth + 1 < actions.len() {
                    let base = model.recurrent_base(&tree.hidden[node], action);
                    for level in 0..LEVELS {
                        tree.hidden[children(node) + level] = model.observe(&base, level);
                    }
                }
            }
        }
        for depth in (0..actions.len()).rev() {
            for node in LAYER_OFFSETS[depth]..LAYER_OFFSETS[depth + 1] {
                let mut scores = tree.logits[node];
                if depth + 1 < actions.len() {
                    for (level, score) in scores.iter_mut().enumerate() {
                        *score += tree.partition[children(node) + level];
                    }
                }
                (tree.partition[node], tree.conditional[node]) = log_partition(&scores);
            }
        }
        tree
    }

    fn loss(
        &self,
        model: &Parameters,
        actions: &[Action],
        observations: &[usize],
        gradient: Option<&mut Parameters>,
    ) -> (f64, Hidden) {
        let mut observed = [None; TREE_NODES];
        let mut score = 0.0;
        let mut node = 0;
        for &level in observations {
            observed[node] = Some(level);
            score += self.logits[node][level];
            node = children(node) + level;
        }
        let loss = self.partition[0] - score;
        let mut root_delta = [0.0; UNITS];
        if let Some(gradient) = gradient {
            let mut mass = [0.0; TREE_NODES];
            mass[0] = 1.0;
            for node in 0..LAYER_OFFSETS[actions.len() - 1] {
                for (level, &conditional) in self.conditional[node].iter().enumerate() {
                    mass[children(node) + level] = mass[node] * conditional;
                }
            }
            let mut adjoints = [[0.0; UNITS]; TREE_NODES];
            for (depth, &action) in actions.iter().enumerate().rev() {
                for node in LAYER_OFFSETS[depth]..LAYER_OFFSETS[depth + 1] {
                    let mut delta = self.conditional[node].map(|weight| mass[node] * weight);
                    if let Some(level) = observed[node] {
                        delta[level] -= 1.0;
                    }
                    model.emission_backward(
                        &self.hidden[node],
                        action,
                        &delta,
                        gradient,
                        &mut adjoints[node],
                    );
                    if depth + 1 < actions.len() {
                        let mut base_delta = [0.0; UNITS];
                        for level in 0..LEVELS {
                            let child = children(node) + level;
                            Parameters::observation_backward(
                                &self.hidden[child],
                                level,
                                &adjoints[child],
                                gradient,
                                &mut base_delta,
                            );
                        }
                        model.recurrent_backward(
                            &self.hidden[node],
                            action,
                            &base_delta,
                            gradient,
                            &mut adjoints[node],
                        );
                    }
                }
            }
            root_delta = adjoints[0];
        }
        (loss, root_delta)
    }
}

fn autoregressive_loss(
    model: &Parameters,
    initial: Hidden,
    actions: &[Action],
    observations: &[usize],
    gradient: Option<&mut Parameters>,
) -> (f64, Hidden) {
    let mut hidden = [[0.0; UNITS]; HORIZON];
    let mut probabilities = [[0.0; LEVELS]; HORIZON];
    hidden[0] = initial;
    let mut loss = 0.0;
    for (index, (&action, &level)) in actions.iter().zip(observations).enumerate() {
        let logits = model.emit(&hidden[index], action);
        let (partition, conditional) = log_partition(&logits);
        probabilities[index] = conditional;
        loss += partition - logits[level];
        if index + 1 < actions.len() {
            hidden[index + 1] = model.step(&hidden[index], action, level);
        }
    }

    let mut delta = [0.0; UNITS];
    if let Some(gradient) = gradient {
        for (index, (&action, &level)) in actions.iter().zip(observations).enumerate().rev() {
            probabilities[index][level] -= 1.0;
            model.emission_backward(
                &hidden[index],
                action,
                &probabilities[index],
                gradient,
                &mut delta,
            );
            if index > 0 {
                delta = model.step_backward(
                    &hidden[index - 1],
                    &hidden[index],
                    actions[index - 1],
                    observations[index - 1],
                    &delta,
                    gradient,
                );
            }
        }
    }
    (loss, delta)
}

#[derive(Clone, Copy)]
struct Window<'a> {
    trace: &'a Trace,
    start: usize,
    end: usize,
}

fn windows<'a>(traces: &[&'a Trace]) -> Vec<Window<'a>> {
    let mut examples = Vec::new();
    for &trace in traces {
        let length = trace.actions.len();
        for start in 0..length {
            for end in (start + 1)..=length.min(start + HORIZON) {
                examples.push(Window { trace, start, end });
            }
        }
    }
    examples
}

fn example_loss(
    model: &Parameters,
    example: Window<'_>,
    objective: Objective,
    mut gradient: Option<&mut Parameters>,
) -> f64 {
    let Window { trace, start, end } = example;
    let initial_level = trace.observations[0];
    let mut prefix = [[0.0; UNITS]; MAX_TRAIN_ACTIONS + 1];
    prefix[0] = model.reset(initial_level);
    for index in 0..start {
        prefix[index + 1] = model.step(
            &prefix[index],
            trace.actions[index],
            trace.observations[index + 1],
        );
    }
    let actions = &trace.actions[start..end];
    let observations = &trace.observations[start + 1..=end];
    let (loss, mut delta) = match objective {
        Objective::Energy => EnergyTree::build(model, prefix[start], actions).loss(
            model,
            actions,
            observations,
            gradient.as_deref_mut(),
        ),
        Objective::Autoregressive => autoregressive_loss(
            model,
            prefix[start],
            actions,
            observations,
            gradient.as_deref_mut(),
        ),
    };
    if let Some(gradient) = gradient {
        for index in (0..start).rev() {
            delta = model.step_backward(
                &prefix[index],
                &prefix[index + 1],
                trace.actions[index],
                trace.observations[index + 1],
                &delta,
                gradient,
            );
        }
        for ((unit, &value), &derivative) in gradient.0[START + initial_level * UNITS..][..UNITS]
            .iter_mut()
            .zip(&prefix[0])
            .zip(&delta)
        {
            *unit += derivative * (1.0 - value * value);
        }
    }
    loss
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn uniform(&mut self) -> f64 {
        (self.next() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    fn shuffle(&mut self, order: &mut [usize]) {
        for end in (1..order.len()).rev() {
            let index = (self.next() % (end as u64 + 1)) as usize;
            order.swap(end, index);
        }
    }
}

struct Adam {
    first: Parameters,
    second: Parameters,
    beta1_power: f64,
    beta2_power: f64,
}

impl Adam {
    fn new() -> Self {
        Self {
            first: Parameters::zero(),
            second: Parameters::zero(),
            beta1_power: 1.0,
            beta2_power: 1.0,
        }
    }

    fn update(
        &mut self,
        model: &mut Parameters,
        mut gradient: Parameters,
        count: usize,
        target: &Parameters,
        rate: f64,
        penalty: f64,
    ) {
        for (index, derivative) in gradient.0.iter_mut().enumerate() {
            *derivative = *derivative / count as f64 + penalty * (model.0[index] - target.0[index]);
        }
        let norm = gradient
            .0
            .iter()
            .map(|&derivative| derivative * derivative)
            .sum::<f64>()
            .sqrt();
        let clip = if norm > MAX_GRADIENT_NORM {
            MAX_GRADIENT_NORM / norm
        } else {
            1.0
        };
        self.beta1_power *= BETA1;
        self.beta2_power *= BETA2;
        for (index, derivative) in gradient.0.into_iter().enumerate() {
            let derivative = derivative * clip;
            self.first.0[index] = BETA1 * self.first.0[index] + (1.0 - BETA1) * derivative;
            self.second.0[index] =
                BETA2 * self.second.0[index] + (1.0 - BETA2) * derivative * derivative;
            let first = self.first.0[index] / (1.0 - self.beta1_power);
            let second = self.second.0[index] / (1.0 - self.beta2_power);
            model.0[index] -= rate * first / (second.sqrt() + ADAM_EPSILON);
        }
    }
}

struct Minibatches {
    order: Vec<usize>,
    rng: SplitMix64,
    optimizers: [Adam; OBJECTIVES.len()],
    updates: usize,
}

impl Minibatches {
    fn new(examples: &[Window<'_>], seed: u64) -> Self {
        Self {
            order: (0..examples.len()).collect(),
            rng: SplitMix64(seed),
            optimizers: std::array::from_fn(|_| Adam::new()),
            updates: 0,
        }
    }

    fn epoch(
        &mut self,
        models: &mut Models,
        examples: &[Window<'_>],
        targets: &Models,
        learning_rate: f64,
        penalty: f64,
    ) {
        self.rng.shuffle(&mut self.order);
        for batch in self.order.chunks(BATCH_SIZE) {
            for (arm, objective) in OBJECTIVES.into_iter().enumerate() {
                let mut gradient = Parameters::zero();
                for &index in batch {
                    example_loss(
                        &models[arm],
                        examples[index],
                        objective,
                        Some(&mut gradient),
                    );
                }
                self.optimizers[arm].update(
                    &mut models[arm],
                    gradient,
                    batch.len(),
                    &targets[arm],
                    learning_rate,
                    penalty,
                );
            }
            self.updates += 1;
        }
    }
}

fn validation_losses(models: &Models, traces: &[&Trace]) -> [f64; OBJECTIVES.len()] {
    let mut totals = [0.0; OBJECTIVES.len()];
    let mut steps = 0;
    for &trace in traces {
        let end = trace.actions.len();
        if end > 0 {
            let start = end.saturating_sub(VALIDATION_TAIL);
            steps += end - start;
            for (arm, objective) in OBJECTIVES.into_iter().enumerate() {
                totals[arm] +=
                    example_loss(&models[arm], Window { trace, start, end }, objective, None);
            }
        }
    }
    totals.map(|total| total / steps as f64)
}

fn condition(model: &Parameters, trace: &Trace) -> Hidden {
    let mut hidden = model.reset(trace.observations[0]);
    for (&action, &level) in trace.actions.iter().zip(&trace.observations[1..]) {
        hidden = model.step(&hidden, action, level);
    }
    hidden
}

fn option_score(
    model: &Parameters,
    mut hidden: Hidden,
    option: &Trace,
    objective: Objective,
) -> f64 {
    let mut score = 0.0;
    for (index, (&action, &level)) in option
        .actions
        .iter()
        .zip(&option.observations[1..])
        .enumerate()
    {
        let logits = model.emit(&hidden, action);
        score += match objective {
            Objective::Energy => logits[level],
            Objective::Autoregressive => logits[level] - log_partition(&logits).0,
        };
        if index + 1 < option.actions.len() {
            hidden = model.step(&hidden, action, level);
        }
    }
    score
}

fn rank<'a>(models: &Models, query: &'a Query) -> Row<'a> {
    let winners = std::array::from_fn(|arm| {
        let prefix = condition(&models[arm], &query.prefix);
        let mut best = (f64::NEG_INFINITY, None);
        for option in &query.options {
            let score = option_score(&models[arm], prefix, &option.trace, OBJECTIVES[arm]);
            if score > best.0 {
                best = (score, Some(option.id.as_str()));
            }
        }
        best.1
    });
    let [energy, autoregressive] = winners;
    Row {
        id: &query.id,
        energy,
        autoregressive,
    }
}

fn run(input: &Input) -> Output<'_> {
    let all_training: Vec<_> = input.training.iter().collect();
    let longest = all_training
        .iter()
        .map(|trace| trace.actions.len())
        .max()
        .unwrap_or(0);
    let (validation, fitting): (Vec<_>, Vec<_>) = all_training
        .iter()
        .copied()
        .partition(|trace| trace.actions.len() == longest && trace.action_word() % 5 == 1);
    let use_holdout =
        !validation.is_empty() && fitting.iter().any(|trace| !trace.actions.is_empty());
    let (fitting, validation) = if use_holdout {
        (fitting.as_slice(), validation.as_slice())
    } else {
        (all_training.as_slice(), all_training.as_slice())
    };
    let fit_windows = windows(fitting);
    let refit_windows = windows(&all_training);
    let all_probes: Vec<_> = input.probes.iter().collect();
    let probe_windows = windows(&all_probes);

    let initial = Parameters::initial(INITIAL_SEED);
    let mut models = [initial.clone(), initial];
    let zero_targets = std::array::from_fn(|_| Parameters::zero());
    let mut split = Minibatches::new(&fit_windows, SPLIT_SEED);
    let mut checkpoint = models.clone();
    let mut selected_epoch = 0;
    let mut selected_losses = [f64::INFINITY; OBJECTIVES.len()];
    for epoch in 1..=SPLIT_EPOCHS {
        split.epoch(
            &mut models,
            &fit_windows,
            &zero_targets,
            SPLIT_RATE,
            WEIGHT_PENALTY,
        );
        if epoch % CHECKPOINT_EVERY == 0 {
            let losses = validation_losses(&models, validation);
            if losses.iter().sum::<f64>() < selected_losses.iter().sum::<f64>() {
                checkpoint = models.clone();
                selected_losses = losses;
                selected_epoch = epoch;
            }
        }
    }
    models = checkpoint;
    let mut refit = Minibatches::new(&refit_windows, REFIT_SEED);
    for _ in 0..REFIT_EPOCHS {
        refit.epoch(
            &mut models,
            &refit_windows,
            &zero_targets,
            REFIT_RATE,
            WEIGHT_PENALTY,
        );
    }
    let anchor = models.clone();
    let mut probe = Minibatches::new(&probe_windows, PROBE_SEED);
    let probe_epochs = if probe_windows.is_empty() {
        0
    } else {
        PROBE_EPOCHS
    };
    for _ in 0..probe_epochs {
        probe.epoch(
            &mut models,
            &probe_windows,
            &anchor,
            PROBE_RATE,
            PROBE_PENALTY,
        );
    }

    let rows = input
        .queries
        .iter()
        .map(|query| rank(&models, query))
        .collect();
    Output {
        rows,
        metadata: json!({
            "hidden_units": UNITS,
            "parameters_per_arm": PARAMETER_COUNT,
            "maximum_horizon": HORIZON,
            "training_rows": all_training.len(),
            "probe_rows": all_probes.len(),
            "selection": {
                "rule": if use_holdout { "held_out_longest_action_words" } else { "pooled_training_fallback" },
                "held_rows": validation.len(),
                "validation_tail": VALIDATION_TAIL,
                "shared_checkpoint": "minimum_mean_paired_validation_nll",
                "checkpoint_every_epochs": CHECKPOINT_EVERY,
                "chosen_epoch": selected_epoch,
                "energy_mean_validation_nll_per_transition": selected_losses[0],
                "autoregressive_mean_validation_nll_per_transition": selected_losses[1],
            },
            "optimizer": {
                "name": "adam",
                "batch_size": BATCH_SIZE,
                "beta1": BETA1,
                "beta2": BETA2,
                "epsilon": ADAM_EPSILON,
                "clip_norm": MAX_GRADIENT_NORM,
                "initialization_seed": format!("{INITIAL_SEED:016x}"),
                "split": {
                    "epochs": SPLIT_EPOCHS,
                    "windows": fit_windows.len(),
                    "updates_per_arm": split.updates,
                    "learning_rate": SPLIT_RATE,
                    "penalty": WEIGHT_PENALTY,
                    "shuffle_seed": format!("{SPLIT_SEED:016x}"),
                },
                "refit": {
                    "epochs": REFIT_EPOCHS,
                    "windows": refit_windows.len(),
                    "updates_per_arm": refit.updates,
                    "learning_rate": REFIT_RATE,
                    "penalty": WEIGHT_PENALTY,
                    "shuffle_seed": format!("{REFIT_SEED:016x}"),
                },
                "probe": {
                    "epochs": probe_epochs,
                    "windows": probe_windows.len(),
                    "updates_per_arm": probe.updates,
                    "learning_rate": PROBE_RATE,
                    "anchor_penalty": PROBE_PENALTY,
                    "shuffle_seed": format!("{PROBE_SEED:016x}"),
                },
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
        "neural input exceeds byte limit",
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

    #[test]
    fn both_two_step_gradients_match_finite_differences_through_prefix() {
        let trace = Trace {
            actions: vec![Action::Reverse, Action::Raise, Action::Take],
            observations: vec![2, 1, 3, 0],
        };
        let example = Window {
            trace: &trace,
            start: 1,
            end: 3,
        };
        let initial = Parameters::initial(INITIAL_SEED);
        let epsilon = 1e-5;
        for (arm, objective) in OBJECTIVES.into_iter().enumerate() {
            let mut gradient = Parameters::zero();
            example_loss(&initial, example, objective, Some(&mut gradient));
            let mut perturbed = initial.clone();
            for parameter in 0..PARAMETER_COUNT {
                perturbed.0[parameter] = initial.0[parameter] + epsilon;
                let upper = example_loss(&perturbed, example, objective, None);
                perturbed.0[parameter] = initial.0[parameter] - epsilon;
                let lower = example_loss(&perturbed, example, objective, None);
                perturbed.0[parameter] = initial.0[parameter];
                let numeric = (upper - lower) / (2.0 * epsilon);
                assert!(
                    (gradient.0[parameter] - numeric).abs() < 2e-8,
                    "arm {arm}, parameter {parameter}: {} versus {numeric}",
                    gradient.0[parameter],
                );
            }
        }
    }

    #[test]
    fn uniform_partition_counts_every_visible_continuation() {
        let model = Parameters::zero();
        let actions = [Action::Raise, Action::Reverse, Action::Take];
        for horizon in 1..=HORIZON {
            let tree = EnergyTree::build(&model, model.reset(1), &actions[..horizon]);
            let expected = (LEVELS.pow(horizon as u32) as f64).ln();
            assert!((tree.partition[0] - expected).abs() < 1e-12);
        }
    }

    #[test]
    fn nonuniform_partition_matches_explicit_three_step_enumeration() {
        let model = Parameters::initial(INITIAL_SEED);
        let actions = [Action::Raise, Action::Reverse, Action::Take];
        let start = 2;
        let initial = model.reset(start);
        let mut option = Trace {
            actions: actions.to_vec(),
            observations: vec![start, 0, 0, 0],
        };
        let mut total = 0.0;
        for first in 0..LEVELS {
            for second in 0..LEVELS {
                for third in 0..LEVELS {
                    option.observations[1..].copy_from_slice(&[first, second, third]);
                    total += option_score(&model, initial, &option, Objective::Energy).exp();
                }
            }
        }
        let tree = EnergyTree::build(&model, initial, &actions);
        assert!((tree.partition[0] - total.ln()).abs() < 1e-12);
    }
}
