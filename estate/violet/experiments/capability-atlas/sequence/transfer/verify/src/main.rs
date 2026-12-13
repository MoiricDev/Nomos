use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::env;
use std::f64::consts::LN_2;
use std::fs;
use std::path::{Path, PathBuf};

const PROTOCOL: &str = "c5dc93088a36f72af9eb823712106493ae612d22";
const PARQUET: &str = "5f1bea067869d04849c0f975a2b29c4ff47d867f484f5010ea5e861eab246d91";
const STATES: [&str; 4] = ["baseline", "zeroed", "sham", "restored"];
const TOLERANCE: f64 = 0.000001;

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn read_json(path: &Path) -> (Value, String) {
    let bytes = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    (serde_json::from_slice(&bytes).unwrap(), hash(&bytes))
}

fn rows(bytes: &[u8]) -> Vec<Value> {
    bytes
        .split(|&byte| byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).unwrap())
        .collect()
}

fn verify_inputs(archive: &Path, manifest: &Value) {
    let parquet = fs::read(archive.join("wikitext-2-raw-test.parquet")).unwrap();
    assert_eq!(hash(&parquet), PARQUET);
    assert_eq!(manifest["parquet_sha256"], PARQUET);
    assert_eq!(manifest["protocol_commit"], PROTOCOL);
    let inputs = fs::read(archive.join("inputs.jsonl")).unwrap();
    assert_eq!(manifest["input_sha256"], hash(&inputs));
    let data = rows(&inputs);
    let cases = manifest["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 16);
    assert_eq!(data.len(), cases.len());
    let mut ids = BTreeSet::new();
    let mut titles = BTreeSet::new();
    for (row, expected) in data.iter().zip(cases) {
        assert_eq!(row["id"], expected["id"]);
        assert!(ids.insert(expected["id"].as_str().unwrap()));
        assert!(titles.insert(expected["title_sha256"].as_str().unwrap()));
        assert_eq!(row["case"]["cap"], 256);
        let prefix = row["case"]["text"].as_str().unwrap().as_bytes();
        assert!((253..=256).contains(&prefix.len()));
        assert_eq!(expected["prefix_bytes"], prefix.len());
        assert_eq!(expected["prefix_sha256"], hash(prefix));
    }
}

fn signs(values: impl IntoIterator<Item = f64>) -> [usize; 3] {
    let mut result = [0; 3];
    for delta in values {
        if delta > TOLERANCE {
            result[0] += 1;
        } else if delta < -TOLERANCE {
            result[2] += 1;
        } else {
            result[1] += 1;
        }
    }
    result
}

fn grade(archive: &Path, fixture: &Value, main: &Value, model: &str, orientation: f64) -> Value {
    let directory = archive.join(model);
    let (identity, identity_hash) = read_json(&directory.join("identity.json"));
    let (worker, worker_hash) = read_json(&archive.join(format!("{model}.worker.json")));
    let predictions = fs::read(directory.join("predictions.jsonl")).unwrap();
    let predictions_hash = hash(&predictions);
    assert_eq!(identity["predictions_sha256"], predictions_hash);
    assert_eq!(identity["input_sha256"], fixture["input_sha256"]);
    assert_eq!(identity["protocol_commit"], PROTOCOL);
    assert_eq!(identity["model"], model);
    assert_eq!(identity["checkpoint_revision"], main["checkpoint_revision"]);
    assert_eq!(
        identity["checkpoint_sha256"]["model.safetensors"],
        main["checkpoint_weights_sha256"]
    );
    assert_eq!(identity["git_commit"], worker["source_revision"]);
    assert_eq!(worker["status"], "passed");
    assert_eq!(worker["worker_exit"], 0);
    assert_eq!(worker["service_exit"], 0);
    assert_eq!(worker["effective"]["cuda_visible"], "");
    assert!(worker["elapsed_seconds"].as_f64().unwrap() < 55.0);
    assert!(worker["memory_peak_bytes"].as_u64().unwrap() <= 16_000_000_000);

    let output = rows(&predictions);
    assert_eq!(output.len(), 17);
    let header = &output[0];
    assert_eq!(header["projection"], main["runtime_projection"]);
    assert_eq!(header["shape"], main["projection_shape"]);
    assert_eq!(header["projection_bytes"], main["projection_bytes"]);
    assert_eq!(header["order"], json!(STATES));
    assert_eq!(header["threads"], 6);
    assert_eq!(header["inter_op_threads"], 1);
    for state in STATES {
        let expected = &main["projection_states"][state];
        let measured = &header["states"][state];
        for field in ["sha256", "changed", "all_zero"] {
            assert_eq!(expected[field], measured[field]);
        }
        let expect_norm = expected["edit_l2"].as_f64().unwrap();
        let measured_norm = measured["edit_l2"].as_f64().unwrap();
        assert!((expect_norm - measured_norm).abs() <= TOLERANCE);
    }
    let cases = fixture["cases"].as_array().unwrap();
    let mut total_nats = [0.0; 4];
    let mut wall_ns = [0; 4];
    let mut cpu_ns = [0; 4];
    let mut total_bytes = 0;
    let mut total_tokens = 0;
    let mut max_restore: f64 = 0.0;
    let mut case_results = Vec::new();
    let mut signed = Vec::new();
    for (row, expected) in output[1..].iter().zip(cases) {
        for field in ["id", "prefix_sha256", "prefix_bytes"] {
            assert_eq!(row[field], expected[field]);
        }
        let bytes = row["prefix_bytes"].as_u64().unwrap();
        let tokens = row["token_counts"]["original"].as_u64().unwrap();
        let mut scores = [0.0; 4];
        total_bytes += bytes;
        total_tokens += tokens;
        for (index, state) in STATES.into_iter().enumerate() {
            let value = &row["scores"][state];
            let calls = value["calls"].as_array().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0]["condition"], "canonical");
            assert_eq!(calls[0]["positions"], tokens);
            wall_ns[index] += calls[0]["wall_ns"].as_u64().unwrap();
            cpu_ns[index] += calls[0]["process_cpu_ns"].as_u64().unwrap();
            let nats = value["prefix_nats"].as_f64().unwrap();
            assert!(nats > 0.0);
            total_nats[index] += nats;
            scores[index] = nats / LN_2 / bytes as f64;
        }
        let restore = (scores[3] - scores[0]).abs();
        assert!(restore <= TOLERANCE);
        max_restore = max_restore.max(restore);
        let contrast = scores[1] - scores[2];
        signed.push(orientation * contrast);
        case_results.push(json!({
            "id": row["id"], "prefix_bytes": bytes, "native_tokens": tokens,
            "baseline_bpb": scores[0], "zeroed_bpb": scores[1], "sham_bpb": scores[2], "restored_bpb": scores[3],
            "zeroed_minus_sham_bpb": contrast, "signed_transfer_bpb": orientation * contrast,
        }));
    }

    let weighted = total_nats.map(|nats| nats / LN_2 / total_bytes as f64);
    let weighted_delta = weighted[1] - weighted[2];
    let directions = signs(signed);
    let weighted_states: Map<_, _> = STATES
        .into_iter()
        .enumerate()
        .map(|(i, state)| {
            (
                state.to_owned(),
                json!({"bpb": weighted[i], "wall_ns": wall_ns[i], "process_cpu_ns": cpu_ns[i]}),
            )
        })
        .collect();
    json!({
        "candidate_commit": identity["git_commit"], "identity_sha256": identity_hash, "worker_sha256": worker_hash,
        "predictions_sha256": predictions_hash, "worker_peak_bytes": worker["memory_peak_bytes"],
        "worker_seconds": worker["elapsed_seconds"], "sandbox_wall_ns": identity["sandbox_wall_ns"],
        "prefix_bytes": total_bytes, "native_tokens": total_tokens, "weighted_states": weighted_states,
        "zeroed_minus_baseline_bpb": weighted[1]-weighted[0], "sham_minus_baseline_bpb": weighted[2]-weighted[0],
        "zeroed_minus_sham_bpb": weighted_delta, "signed_transfer_bpb": orientation * weighted_delta,
        "signed_positive_tied_negative": directions,
        "prespecified_direction_replicated": orientation * weighted_delta > 0.0 && directions[0] >= 12,
        "max_restore_error_bpb": max_restore, "cases": case_results,
    })
}

fn main() {
    let mut arguments = env::args_os().skip(1);
    let archive = PathBuf::from(arguments.next().expect("transfer archive"));
    let fixture_file = PathBuf::from(arguments.next().expect("tracked transfer fixture"));
    let main_result = PathBuf::from(arguments.next().expect("main-study result"));
    let (fixture, fixture_hash) = read_json(&fixture_file);
    assert_eq!(fixture_hash, read_json(&archive.join("inputs.json")).1);
    verify_inputs(&archive, &fixture);
    let (main, main_hash) = read_json(&main_result);
    let models: Map<_, _> = [("gpt2", -1.0), ("mamba-130m", 1.0)]
        .into_iter()
        .map(|(model, direction)| {
            let evidence = grade(&archive, &fixture, &main["models"][model], model, direction);
            (model.to_owned(), evidence)
        })
        .collect();
    let report = json!({
        "protocol_commit": PROTOCOL, "fixture_manifest_sha256": fixture_hash, "xsum_reference_sha256": main_hash,
        "models": models, "verifier_source_sha256": hash(include_bytes!("main.rs")),
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
