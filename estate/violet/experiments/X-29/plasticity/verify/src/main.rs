//! Reconstruct paired continuation losses from frozen candidate readouts.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::env;
use std::f64::consts::LN_2;
use std::fs;
use std::path::Path;

const CANDIDATE: &str = "913e8e44ae2fc5037079f585353511051d4b417d";
const CASES: usize = 8;
const TARGETS: usize = 16;
const TIE: f64 = 0.000001;

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn json_file(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn summarize(arm: &Value, rate: f64) -> f64 {
    assert_eq!(arm["rate"].as_f64(), Some(rate));
    let selected = arm["selected"].as_array().unwrap();
    let partitions = arm["log_partition"].as_array().unwrap();
    assert_eq!(selected.len(), TARGETS);
    assert_eq!(partitions.len(), TARGETS);
    let mut nll = 0.0;
    for (target, partition) in selected.iter().zip(partitions) {
        let term = partition.as_f64().unwrap() - target.as_f64().unwrap();
        assert!(term.is_finite() && term >= 0.0);
        nll += term;
    }
    nll / (TARGETS as f64 * LN_2)
}

fn main() {
    let args: Vec<_> = env::args_os().collect();
    assert!(
        (3..=4).contains(&args.len()),
        "usage: verify-ttt-plasticity RUN_DIR INPUT_LOCK [EXPECTED_CANDIDATE]"
    );
    let candidate = args
        .get(3)
        .map(|value| value.to_str().unwrap())
        .unwrap_or(CANDIDATE);
    let archive = Path::new(&args[1]);
    let lock = json_file(Path::new(&args[2]));
    let identity = json_file(&archive.join("identity.json"));
    let all_source = fs::read(archive.join("inputs.jsonl")).unwrap();
    let all_predictions = fs::read(archive.join("predictions.jsonl")).unwrap();
    assert_eq!(identity["source_revision"], candidate);
    assert_eq!(identity["input_sha256"], hash(&all_source));
    assert_eq!(lock["input_sha256"], identity["input_sha256"]);
    assert_eq!(identity["predictions_sha256"], hash(&all_predictions));
    assert_eq!(lock["checkpoint"], identity["checkpoint"]);
    assert_eq!(lock["prefix_tokens"], 32);
    assert_eq!(lock["contexts_tokens"], 48);
    let native_rate = lock
        .get("native_learning_rate")
        .map(|rate| rate.as_f64().unwrap())
        .unwrap_or(1.0);
    assert!(native_rate.is_finite() && native_rate > 0.0);

    let mut output: Vec<Value> = std::str::from_utf8(&all_predictions)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(output.len(), CASES + 1);
    let runtime = output.remove(0);
    assert_eq!(runtime["runtime"]["layers"], 12);
    assert_eq!(runtime["runtime"]["torch_threads"], 2);
    let ids = lock["case_ids"].as_array().unwrap();
    assert_eq!(ids.len(), CASES);

    let mut counts = [0; 3];
    let mut summaries = Vec::new();
    let mut totals = [0.0; 2];
    let mut forward_time = [0.0; 3];
    for (index, (case, id)) in output.iter().zip(ids).enumerate() {
        assert_eq!(&case["id"], id);
        let tokens = case["input_ids"].as_array().unwrap();
        assert_eq!(tokens.len(), 48);
        assert_eq!(tokens[0], 1);
        assert!(
            tokens
                .iter()
                .all(|token| token.as_u64().is_some_and(|x| x < 32_000))
        );
        assert_eq!(case["restore_equal"], true);
        let arms = &case["arms"];
        assert_eq!(arms["native"]["sha256"], arms["restore"]["sha256"]);
        assert_eq!(arms["native"]["selected"], arms["restore"]["selected"]);
        assert_eq!(
            arms["native"]["log_partition"],
            arms["restore"]["log_partition"]
        );
        if index == 0 {
            for arm in ["native", "zero"] {
                assert_eq!(
                    arms[arm]["last_input_perturbation_max_abs_error"].as_f64(),
                    Some(0.0)
                );
            }
        }
        let native = summarize(&arms["native"], native_rate);
        let zero = summarize(&arms["zero"], 0.0);
        assert_eq!(native, summarize(&arms["restore"], native_rate));
        for (index, arm) in ["native", "zero", "restore"].iter().enumerate() {
            let time = arms[arm]["forward_wall_seconds"].as_f64().unwrap();
            assert!(time.is_finite() && time > 0.0);
            forward_time[index] += time;
        }
        totals[0] += native;
        totals[1] += zero;
        let delta = zero - native;
        let bucket = if delta > TIE {
            0
        } else if delta < -TIE {
            2
        } else {
            1
        };
        counts[bucket] += 1;
        summaries.push(json!({"id":id,"native_bits_per_token":native,
                               "zero_bits_per_token":zero,"zero_minus_native_bits_per_token":delta}));
    }
    let descriptive_support = totals[0] < totals[1] && counts[0] >= 6;
    let report = json!({
        "candidate_revision": candidate,
        "predictions_sha256": hash(&all_predictions),
        "input_sha256": hash(&all_source),
        "roots": CASES,
        "target_tokens_per_root": TARGETS,
        "native_learning_rate": native_rate,
        "native_bits_per_token": totals[0] / CASES as f64,
        "zero_bits_per_token": totals[1] / CASES as f64,
        "zero_minus_native_bits_per_token": (totals[1] - totals[0]) / CASES as f64,
        "native_wins_ties_losses": counts,
        "descriptive_support": descriptive_support,
        "restore_equal": true,
        "first_root_last_input_perturbation_prefix_equal": true,
        "forward_time_seconds_native_zero_restore": forward_time,
        "runtime": runtime["runtime"],
        "by_article": summaries,
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
