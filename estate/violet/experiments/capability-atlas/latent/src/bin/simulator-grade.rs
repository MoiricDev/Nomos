use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

const SEEDS: usize = 16;
const PLANS: usize = 8;
const EPSILON: f64 = 1e-9;
type Rows = BTreeMap<String, Value>;
type Triple = [f64; 3];

fn input(archive: &Path, name: &str) -> Result<Rows, Box<dyn Error>> {
    let mut result = Rows::new();
    for line in BufReader::new(File::open(archive.join(name))?).lines() {
        let row: Value = serde_json::from_str(&line?)?;
        let id = row["id"].as_str().ok_or("missing case ID")?.to_owned();
        if result.insert(id, row).is_some() {
            return Err("duplicate simulator case".into());
        }
    }
    if result.len() != SEEDS {
        return Err("wrong number of simulator episodes".into());
    }
    Ok(result)
}

fn array(value: &Value, length: usize) -> Result<&[Value], Box<dyn Error>> {
    value
        .as_array()
        .filter(|items| items.len() == length)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("expected {length} items").into())
}

fn numbers(value: &Value, length: usize) -> Result<Vec<f64>, Box<dyn Error>> {
    array(value, length)?
        .iter()
        .map(|value| {
            value
                .as_f64()
                .filter(|number| number.is_finite())
                .ok_or_else(|| "expected finite numeric coordinate".into())
        })
        .collect()
}

fn embeddings(value: &Value) -> Result<Vec<[Vec<f64>; 2]>, Box<dyn Error>> {
    array(value, PLANS)?
        .iter()
        .map(|branch| {
            let frames = array(branch, 2)?;
            Ok([numbers(&frames[0], 192)?, numbers(&frames[1], 192)?])
        })
        .collect()
}

fn mse(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>() / a.len() as f64
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn actual_errors(state: &[f64], target: &[f64]) -> Triple {
    let angle = (state[4] - target[4])
        .abs()
        .rem_euclid(std::f64::consts::TAU);
    [
        distance(state, target),
        distance(&state[2..], &target[2..]),
        angle.min(std::f64::consts::TAU - angle),
    ]
}

fn geometric_endpoints(initial: &[f64], actions: &Value) -> Result<Vec<[f64; 2]>, Box<dyn Error>> {
    let gain = 100.0 * (1.0 - 0.99_f64.powi(10));
    array(actions, PLANS)?
        .iter()
        .map(|branch| {
            let mut endpoint = [initial[0], initial[1]];
            for step in array(branch, 10)? {
                let vector = numbers(step, 2)?;
                for axis in 0..2 {
                    endpoint[axis] += gain * vector[axis];
                }
            }
            Ok(endpoint.map(|value| value.clamp(15.0, 497.0)))
        })
        .collect()
}

#[derive(Default)]
struct Rating {
    top: f64,
    mrr: f64,
    tied_goals: usize,
    max_tie: usize,
    actual: Triple,
}

impl Rating {
    fn grade(&mut self, costs: &[f64], label: usize, outcomes: &[Vec<f64>]) -> Triple {
        let best = costs.iter().copied().fold(f64::INFINITY, f64::min);
        let selected = costs
            .iter()
            .position(|&value| value <= best + EPSILON)
            .expect("cost minimum");
        let labeled = costs[label];
        let better = costs
            .iter()
            .filter(|&&score| score < labeled - EPSILON)
            .count();
        let tied = costs
            .iter()
            .filter(|&&score| (score - labeled).abs() <= EPSILON)
            .count();
        self.tied_goals += usize::from(tied > 1);
        self.max_tie = self.max_tie.max(tied);
        self.top += if better == 0 { 1.0 / tied as f64 } else { 0.0 };
        self.mrr += ((better + 1)..=(better + tied))
            .map(|rank| 1.0 / rank as f64)
            .sum::<f64>()
            / tied as f64;
        let errors = actual_errors(&outcomes[selected], &outcomes[label]);
        for (total, delta) in self.actual.iter_mut().zip(errors) {
            *total += delta;
        }
        errors
    }

    fn result(&self) -> Value {
        let n = (SEEDS * PLANS) as f64;
        json!({"expected_top1": self.top / n, "expected_mrr": self.mrr / n,
            "target_tie_cases": self.tied_goals, "target_largest_tie": self.max_tie,
            "mean_selected_actual_errors_agent_px_block_px_angle_rad": self.actual.map(|x| x / n)})
    }
}

fn score(archive: &Path) -> Result<Value, Box<dyn Error>> {
    let truth = input(archive, "simulator.states.jsonl")?;
    let plans = input(archive, "simulator-predict-01.predictions.jsonl")?;
    let goals = input(archive, "simulator-encode-01.predictions.jsonl")?;
    if !truth.keys().eq(plans.keys()) || !truth.keys().eq(goals.keys()) {
        return Err("mismatched simulator case IDs".into());
    }
    let mut native = Rating::default();
    let mut geometry = Rating::default();
    let mut forecast_mse = [0.0; 2];
    let mut persistence_mse = [0.0; 2];
    let mut native_wins = [0; 2];
    let mut costs = [0.0; 2];
    let mut seed_outcomes = BTreeMap::new();
    for (id, physical) in &truth {
        let forecast = embeddings(&plans[id]["plans"])?;
        let target = embeddings(&goals[id]["targets"])?;
        let outcomes = array(&physical["future_states"], PLANS)?
            .iter()
            .map(|branch| numbers(&array(branch, 2)?[1], 7))
            .collect::<Result<Vec<_>, _>>()?;
        let estimate = geometric_endpoints(
            &numbers(&physical["state_step10"], 7)?,
            &physical["future_actions"],
        )?;
        let raw_persist = array(&plans[id]["persistence"], 2)?;
        let persistent = [
            numbers(&raw_persist[0], 192)?,
            numbers(&raw_persist[1], 192)?,
        ];
        let mut seed_native = [0.0; 3];
        let mut seed_geometry = [0.0; 3];
        for label in 0..PLANS {
            let native_scores: Vec<_> = forecast
                .iter()
                .map(|branch| mse(&branch[1], &target[label][1]))
                .collect();
            let geometric_scores: Vec<_> = estimate
                .iter()
                .map(|endpoint| distance(endpoint, &outcomes[label]).powi(2))
                .collect();
            for (total, delta) in
                seed_native
                    .iter_mut()
                    .zip(native.grade(&native_scores, label, &outcomes))
            {
                *total += delta / PLANS as f64;
            }
            for (total, delta) in
                seed_geometry
                    .iter_mut()
                    .zip(geometry.grade(&geometric_scores, label, &outcomes))
            {
                *total += delta / PLANS as f64;
            }
            for step in 0..2 {
                let forecast_error = mse(&forecast[label][step], &target[label][step]);
                let persistence_error = mse(&persistent[step], &target[label][step]);
                let n = (SEEDS * PLANS) as f64;
                forecast_mse[step] += forecast_error / n;
                persistence_mse[step] += persistence_error / n;
                native_wins[step] += usize::from(forecast_error < persistence_error);
            }
        }
        let difference =
            std::array::from_fn::<_, 3, _>(|index| seed_native[index] - seed_geometry[index]);
        seed_outcomes.insert(id, difference);
        costs[0] += plans[id]["seconds"]
            .as_f64()
            .ok_or("missing simulator forecast time")?;
        costs[1] += goals[id]["seconds"]
            .as_f64()
            .ok_or("missing simulator target encode time")?;
    }
    let random_mrr = (1..=PLANS).map(|rank| 1.0 / rank as f64).sum::<f64>() / PLANS as f64;
    Ok(
        json!({"simulator_seeds": SEEDS, "executed_plan_branches": SEEDS * PLANS,
        "goal_queries": SEEDS * PLANS, "latent_goal_plan_pairs": SEEDS * PLANS * PLANS, "horizons_steps": [15, 20],
        "native": native.result(), "privileged_geometry": geometry.result(),
        "random_label_expected_top1": 1.0 / PLANS as f64, "random_label_expected_mrr": random_mrr,
        "native_own_target_mse": forecast_mse, "persistence_own_target_mse": persistence_mse,
        "native_strict_mse_wins_over_persistence": native_wins,
        "per_seed_native_minus_geometry_actual_errors_agent_px_block_px_angle_rad": seed_outcomes,
        "forecast_and_encoder_model_wall_seconds": costs}),
    )
}

fn main() -> Result<(), Box<dyn Error>> {
    let archive = std::env::args_os()
        .nth(1)
        .ok_or("usage: simulator-grade ARCHIVE")?;
    let archive = Path::new(&archive);
    let result = score(archive)?;
    let mut output = File::options()
        .write(true)
        .create_new(true)
        .open(archive.join("simulator-scores-01.json"))?;
    serde_json::to_writer_pretty(&mut output, &result)?;
    writeln!(output)?;
    Ok(())
}
