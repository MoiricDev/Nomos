use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

const TEXT_ROWS: usize = 48;
const PUSH_ROWS: usize = 24;
const DIMENSIONS: usize = 192;
const TIE_EPSILON: f64 = 1e-9;
const ARMS: [&str; 5] = [
    "native",
    "mean_actions",
    "reverse",
    "cyclic_other",
    "persistence",
];

type Rows = BTreeMap<String, Value>;
type Frames = [Vec<f64>; 2];

fn read_rows(path: &Path, count: usize) -> Result<Rows, Box<dyn Error>> {
    let reader = BufReader::new(File::open(path)?);
    let mut rows = Rows::new();
    for line in reader.lines() {
        let row: Value = serde_json::from_str(&line?)?;
        let id = row["id"].as_str().ok_or("missing ID")?.to_owned();
        if rows.insert(id, row).is_some() {
            return Err(format!("duplicate row in {}", path.display()).into());
        }
    }
    if rows.len() != count {
        return Err(format!(
            "expected {count} rows in {}, got {}",
            path.display(),
            rows.len()
        )
        .into());
    }
    Ok(rows)
}

fn exact_two_sided_sign_test(wins: usize, losses: usize) -> f64 {
    let total = wins + losses;
    let mut mass = 2.0_f64.powi(-(total as i32));
    let mut tail = mass;
    for index in 1..=wins.min(losses) {
        mass *= (total + 1 - index) as f64 / index as f64;
        tail += mass;
    }
    (2.0 * tail).min(1.0)
}

fn compare(native: &[bool], control: &[bool]) -> Value {
    let mut wins = 0;
    let mut losses = 0;
    for (&a, &b) in native.iter().zip(control) {
        wins += usize::from(a && !b);
        losses += usize::from(b && !a);
    }
    json!({"native_only": wins, "control_only": losses, "p_exact_two_sided": exact_two_sided_sign_test(wins, losses)})
}

fn text_grade(
    archive: &Path,
    task: &str,
    modes: &[&str],
    count: usize,
) -> Result<Value, Box<dyn Error>> {
    let refs = read_rows(&archive.join(format!("{task}.refs.jsonl")), TEXT_ROWS)?;
    let refs: Rows = refs.into_iter().take(count).collect();
    let predictions = read_rows(&archive.join(format!("{task}-01.predictions.jsonl")), count)?;
    if !refs.keys().eq(predictions.keys()) {
        return Err("reference and prediction IDs differ".into());
    }
    let mut correctness = BTreeMap::new();
    let mut results = BTreeMap::new();
    for &mode in modes {
        let mut correct = Vec::new();
        let mut parseable = 0;
        let mut tokens = 0;
        let mut at_cap = 0;
        let mut seconds = 0.0;
        let mut interventions = 0;
        for (id, row) in &refs {
            let reference = row.get("answer").ok_or("reference answer missing")?;
            let arm = &predictions[id]["arms"][mode];
            let answer = arm.get("answer").ok_or("prediction answer missing")?;
            let token_count = arm["tokens"].as_u64().ok_or("invalid token count")?;
            let count = arm["interventions"]
                .as_u64()
                .ok_or("invalid count of intervention calls")?;
            let elapsed = arm["seconds"].as_f64().ok_or("invalid inference time")?;
            let is_boolean = task == "prontoqa_boolean";
            let valid_type = if is_boolean {
                answer.is_boolean()
            } else {
                answer.is_number()
            };
            let cap = if is_boolean { 32 } else { 256 };
            if (!answer.is_null() && !valid_type)
                || (is_boolean && !reference.is_boolean())
                || (!is_boolean && !reference.is_number())
                || elapsed < 0.0
                || token_count > cap
                || count != if mode == "direct" { 0 } else { 6 }
            {
                return Err(format!("invalid {mode} prediction on {id}").into());
            }
            parseable += usize::from(valid_type);
            correct.push(
                valid_type
                    && if is_boolean {
                        answer == reference
                    } else {
                        answer.as_f64() == reference.as_f64()
                    },
            );
            tokens += token_count;
            at_cap += usize::from(token_count == cap);
            seconds += elapsed;
            interventions += count;
        }
        results.insert(
            mode,
            json!({"correct": correct.iter().filter(|value| **value).count(),
            "parseable": parseable, "emitted_answer_tokens": tokens, "budget_cap_cases": at_cap,
            "model_wall_seconds": seconds, "intervened_slots": interventions}),
        );
        correctness.insert(mode, correct);
    }
    let comparisons: BTreeMap<_, _> = modes
        .iter()
        .filter(|mode| **mode != "native")
        .map(|mode| (*mode, compare(&correctness["native"], &correctness[mode])))
        .collect();
    Ok(json!({"cases": count, "arms": results, "versus_native": comparisons}))
}

fn frames(value: &Value) -> Result<Frames, Box<dyn Error>> {
    let frame = |index: usize| -> Result<Vec<f64>, Box<dyn Error>> {
        let values = value[index].as_array().ok_or("missing latent vector")?;
        if values.len() != DIMENSIONS {
            return Err("wrong latent dimensions".into());
        }
        values
            .iter()
            .map(|value| {
                value
                    .as_f64()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| "nonfinite or invalid latent coordinate".into())
            })
            .collect()
    };
    if value.as_array().map(Vec::len) != Some(2) {
        return Err("wrong latent horizon".into());
    }
    Ok([frame(0)?, frame(1)?])
}

fn mse(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>() / DIMENSIONS as f64
}

#[derive(Default)]
struct Retrieval {
    top: f64,
    mrr: f64,
    tie_cases: usize,
    largest_tie: usize,
}

impl Retrieval {
    fn add(&mut self, distances: &[f64], label: usize) {
        let distance = distances[label];
        let better = distances
            .iter()
            .filter(|&&candidate| candidate < distance - TIE_EPSILON)
            .count();
        let tied = distances
            .iter()
            .filter(|&&candidate| (candidate - distance).abs() <= TIE_EPSILON)
            .count();
        self.tie_cases += usize::from(tied > 1);
        self.largest_tie = self.largest_tie.max(tied);
        self.top += if better == 0 { 1.0 / tied as f64 } else { 0.0 };
        self.mrr += ((better + 1)..=(better + tied))
            .map(|rank| 1.0 / rank as f64)
            .sum::<f64>()
            / tied as f64;
    }

    fn result(&self) -> Value {
        json!({"expected_top1": self.top / PUSH_ROWS as f64, "expected_mrr": self.mrr / PUSH_ROWS as f64,
            "target_tie_cases": self.tie_cases, "target_largest_tie": self.largest_tie})
    }
}

fn world_grade(archive: &Path) -> Result<Value, Box<dyn Error>> {
    let inputs = read_rows(&archive.join("pusht.cases.jsonl"), PUSH_ROWS)?;
    let predicted = read_rows(&archive.join("pusht-01.predictions.jsonl"), PUSH_ROWS)?;
    let reference = read_rows(
        &archive.join("pusht-encode-01.predictions.jsonl"),
        PUSH_ROWS,
    )?;
    if !inputs.keys().eq(predicted.keys()) || !reference.keys().eq(predicted.keys()) {
        return Err("PushT case, forecast and target IDs differ".into());
    }
    let ids: Vec<_> = predicted.keys().map(String::as_str).collect();
    let targets: Vec<_> = reference
        .values()
        .map(|row| frames(&row["targets"]))
        .collect::<Result<_, _>>()?;
    let mut target_retrieval: BTreeMap<_, _> = ARMS
        .iter()
        .map(|arm| (*arm, Retrieval::default()))
        .collect();
    let mut plan_retrieval = Retrieval::default();
    let mut mean_mse: BTreeMap<_, [f64; 2]> = BTreeMap::new();
    let mut native_wins: BTreeMap<_, [usize; 2]> = BTreeMap::new();
    let mut future_seconds = 0.0;
    let mut target_seconds = 0.0;
    for (index, (id, row)) in predicted.iter().enumerate() {
        let candidates: Vec<_> = row["candidate_ids"]
            .as_array()
            .ok_or("missing candidate IDs")?
            .iter()
            .map(|value| value.as_str().ok_or("invalid candidate ID"))
            .collect::<Result<_, _>>()?;
        let plans = row["plans"].as_array().ok_or("missing predicted plans")?;
        if candidates != ids || plans.len() != PUSH_ROWS {
            return Err("incomplete or misaligned crossed plan matrix".into());
        }
        let native = frames(&row["controls"]["native"])?;
        if native != frames(&plans[index])?
            || frames(&row["controls"]["cyclic_other"])? != frames(&plans[(index + 1) % PUSH_ROWS])?
        {
            return Err("matched arm does not correspond to crossed plan identity".into());
        }
        let matched = &targets[index];
        let native_mse = [mse(&native[0], &matched[0]), mse(&native[1], &matched[1])];
        let plan_scores: Vec<_> = plans
            .iter()
            .map(|plan| Ok(mse(&frames(plan)?[1], &matched[1])))
            .collect::<Result<_, Box<dyn Error>>>()?;
        plan_retrieval.add(&plan_scores, index);
        for arm in ARMS {
            let forecast = frames(&row["controls"][arm])?;
            let gallery: Vec<_> = targets
                .iter()
                .map(|target| mse(&forecast[1], &target[1]))
                .collect();
            target_retrieval
                .get_mut(arm)
                .expect("all arms present")
                .add(&gallery, index);
            for horizon in 0..2 {
                let error = mse(&forecast[horizon], &matched[horizon]);
                mean_mse.entry(arm).or_default()[horizon] += error / PUSH_ROWS as f64;
                if arm != "native" {
                    native_wins.entry(arm).or_default()[horizon] +=
                        usize::from(native_mse[horizon] < error);
                }
            }
        }
        future_seconds += row["seconds"]
            .as_f64()
            .ok_or("missing forecast wall time")?;
        target_seconds += reference[id]["seconds"]
            .as_f64()
            .ok_or("missing encoder wall time")?;
    }
    let ranked: BTreeMap<_, _> = target_retrieval
        .iter()
        .map(|(name, retrieval)| (*name, retrieval.result()))
        .collect();
    let k = PUSH_ROWS as f64;
    let random_mrr = (1..=PUSH_ROWS).map(|rank| 1.0 / rank as f64).sum::<f64>() / k;
    let gallery_separation: Vec<_> = targets
        .iter()
        .enumerate()
        .flat_map(|(i, a)| targets[i + 1..].iter().map(move |b| mse(&a[1], &b[1])))
        .collect();
    let separation = gallery_separation
        .iter()
        .copied()
        .fold((f64::INFINITY, 0.0_f64), |(low, high), value| {
            (low.min(value), high.max(value))
        });
    Ok(
        json!({"episodes": PUSH_ROWS, "crossed_plan_query_pairs": PUSH_ROWS * PUSH_ROWS,
        "forecasts_include_extra_plans_per_query": 2, "horizons_steps": [35, 40],
        "tie_absolute_mse_epsilon": TIE_EPSILON, "random_label_expected_top1": 1.0 / k,
        "random_label_expected_mrr": random_mrr, "mean_own_target_mse": mean_mse, "paired_native_strict_wins": native_wins,
        "plan_retrieval_step40": plan_retrieval.result(), "target_retrieval_step40": ranked,
        "target_gallery_pairwise_mse_step40_min_max": separation,
        "rollouts_wall_seconds": future_seconds, "target_encoding_wall_seconds": target_seconds}),
    )
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let archive = args
        .next()
        .ok_or("usage: atlas-latent-grade ARCHIVE [CODI_COUNT]")?;
    let archive = Path::new(&archive);
    let count = match args.next() {
        Some(number) => number.to_str().ok_or("invalid CODI case count")?.parse()?,
        None => TEXT_ROWS,
    };
    if count > TEXT_ROWS || args.next().is_some() {
        return Err("expected at most 48 contiguous CODI cases".into());
    }
    let coconut = text_grade(
        archive,
        "prontoqa_boolean",
        &["native", "zero", "shift", "direct"],
        TEXT_ROWS,
    )?;
    let lewm = world_grade(archive)?;
    let codi = if count == 0 {
        Value::Null
    } else {
        text_grade(
            archive,
            "gsm8k_numeric",
            &["native", "zero", "shift"],
            count,
        )?
    };
    let result = json!({"coconut": coconut, "codi": codi, "lewm": lewm});
    let mut output = File::options()
        .create_new(true)
        .write(true)
        .open(archive.join(format!("scores-codi-{count:02}.json")))?;
    serde_json::to_writer_pretty(&mut output, &result)?;
    writeln!(output)?;
    Ok(())
}
