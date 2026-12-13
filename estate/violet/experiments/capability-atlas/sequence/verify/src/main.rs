use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::env;
use std::f64::consts::LN_2;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const CANDIDATE: &str = "624e035f7dbda69472c95f6b5a5e5309f52b6283";
const PROTOCOL: &str = "cc5f74b9b46ce4cf068dc143c1cb96ff1c4f9b8c";
const PARQUET: &str = "224e9dbc6fed987759c1954603b43cb280b8d475d78893779130aa707d967ed7";
const STATES: [&str; 4] = ["baseline", "zeroed", "sham", "restored"];
const METRICS: [&str; 3] = ["prefix_nats", "intact_suffix_nats", "rotated_suffix_nats"];
const TOLERANCE: f64 = 0.000001;

struct Model {
    tag: &'static str,
    key: &'static str,
    revision: &'static str,
    weights: &'static str,
    tensor: &'static str,
    stored_tensor: &'static str,
    width: u64,
    bos: u64,
}

const MODELS: [Model; 2] = [
    Model {
        tag: "gpt2",
        key: "gpt2",
        revision: "607a30d783dfa663caf39e06633721c8d4cfcd7e",
        weights: "248dfc3911869ec493c76e65bf2fcf7f615828b0254c12b473182f0f81d3a707",
        tensor: "transformer.h.5.attn.c_proj.weight",
        stored_tensor: "h.5.attn.c_proj.weight",
        width: 768,
        bos: 50256,
    },
    Model {
        tag: "mamba",
        key: "mamba-130m",
        revision: "1e76775f628fbf1350fbe4dbb3d971ba64af25a1",
        weights: "1a5ed29c492ef4d485df3b7c2c8109771696589855b2162ad1ba618b6067cbea",
        tensor: "backbone.layers.11.mixer.out_proj.weight",
        stored_tensor: "backbone.layers.11.mixer.out_proj.weight",
        width: 1536,
        bos: 0,
    },
];

struct File {
    bytes: Vec<u8>,
    digest: String,
}

impl File {
    fn read(path: &Path) -> Self {
        let bytes = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let digest = digest(&bytes);
        Self { bytes, digest }
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).expect("valid JSON")
    }

    fn rows(&self) -> Vec<Value> {
        self.bytes
            .split(|&byte| byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).expect("valid JSONL"))
            .collect()
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn text(value: &Value) -> &str {
    value.as_str().expect("string evidence field")
}

fn count(value: &Value) -> u64 {
    value.as_u64().expect("count evidence field")
}

fn number(value: &Value) -> f64 {
    value.as_f64().expect("finite numeric evidence field")
}

fn array(value: &Value) -> &[Value] {
    value.as_array().expect("array evidence field")
}

fn bpb(nats: f64, bytes: u64) -> f64 {
    nats / LN_2 / bytes as f64
}

fn metric_bytes(row: &Value, metric: &str) -> u64 {
    count(
        &row[if metric == "prefix_nats" {
            "prefix_bytes"
        } else {
            "suffix_bytes"
        }],
    )
}

fn state_score(row: &Value, state: &str, metric: &str) -> f64 {
    bpb(
        number(&row["scores"][state][metric]),
        metric_bytes(row, metric),
    )
}

fn weight_metadata(header: &Value) -> Value {
    let mut states = header["states"].clone();
    for state in STATES {
        states[state]
            .as_object_mut()
            .unwrap()
            .remove("update_wall_ns");
    }
    states
}

fn verify_fixture(archive: &Path, manifest: &Value) {
    assert_eq!(manifest["protocol_commit"], PROTOCOL);
    let parquet = File::read(&archive.join("xsum-test.parquet"));
    assert_eq!(manifest["parquet_sha256"], PARQUET);
    assert_eq!(parquet.digest, PARQUET);
    let mut seen: BTreeSet<_> = array(&manifest["excluded_test_ids"])
        .iter()
        .map(text)
        .collect();
    assert_eq!(seen.len(), 16);

    for shard in array(&manifest["shards"]) {
        let file = File::read(&archive.join(text(&shard["name"])));
        assert_eq!(shard["sha256"], file.digest);
        let rows = file.rows();
        let cases = array(&shard["cases"]);
        assert_eq!(cases.len(), 4);
        assert_eq!(rows.len(), cases.len());
        for ((row, case), cap) in rows.iter().zip(cases).zip([256, 512, 1024, 1536]) {
            assert_eq!(row["id"], case["id"]);
            assert!(seen.insert(text(&case["id"])), "overlapping fixture IDs");
            assert_eq!(row["case"]["kind"], "article");
            assert_eq!(row["case"]["cap"], cap);
            assert_eq!(case["cap"], cap);
            let bytes = text(&row["case"]["text"]).as_bytes();
            assert_eq!(case["prefix_bytes"], bytes.len());
            assert!(bytes.len() <= cap && bytes.len() + 3 >= cap);
            assert_eq!(case["prefix_sha256"], digest(bytes));
            let found: Vec<_> = [4, 2]
                .into_iter()
                .map(|divisor| {
                    bytes[..cap / divisor]
                        .iter()
                        .rposition(|byte| *byte == b' ')
                        .unwrap()
                })
                .collect();
            assert_eq!(case["cuts"], json!(found));
            assert_eq!(case["suffix_sha256"], digest(&bytes[found[1]..]));
        }
    }
    assert_eq!(seen.len(), 24);
}

fn run(
    archive: &Path,
    model: &Model,
    name: &str,
    index: usize,
    shard: &Value,
) -> (Value, Vec<Value>, Value) {
    let identity_file = File::read(&archive.join(name).join("identity.json"));
    let worker_file = File::read(&archive.join(format!("{name}.worker.json")));
    let predictions = File::read(&archive.join(name).join("predictions.jsonl"));
    let identity = identity_file.json();
    let worker = worker_file.json();
    assert_eq!(worker["status"], "passed");
    assert_eq!(worker["service_exit"], 0);
    assert_eq!(worker["worker_exit"], 0);
    assert_eq!(worker["source_revision"], CANDIDATE);
    assert_eq!(identity["git_commit"], CANDIDATE);
    assert_eq!(identity["protocol_commit"], PROTOCOL);
    assert_eq!(identity["shard"], index);
    assert_eq!(identity["input_sha256"], shard["sha256"]);
    assert_eq!(identity["predictions_sha256"], predictions.digest);
    assert_eq!(identity["model"], model.key);
    assert_eq!(identity["checkpoint_revision"], model.revision);
    assert_eq!(
        identity["checkpoint_sha256"]["model.safetensors"],
        model.weights
    );
    assert_eq!(identity["runtime"]["use_cache"], false);
    assert_eq!(identity["runtime"]["precision"], "FP32");
    assert_eq!(identity["runtime"]["batch"], 1);
    assert_eq!(worker["effective"]["cuda_visible"], "");
    let memory = count(&worker["memory_peak_bytes"]);
    let elapsed = number(&worker["elapsed_seconds"]);
    assert!((1..=16_000_000_000).contains(&memory));
    assert!(0.0 < elapsed && elapsed < 55.0);

    let mut rows = predictions.rows().into_iter();
    let header = rows.next().expect("projection evidence");
    assert_eq!(header["projection"], model.tensor);
    assert_eq!(header["shape"], json!([768, model.width]));
    assert_eq!(header["projection_elements"], 768 * model.width);
    assert_eq!(header["projection_bytes"], 4 * 768 * model.width);
    assert_eq!(header["bos"], model.bos);
    assert_eq!(header["threads"], 6);
    assert_eq!(header["inter_op_threads"], 1);
    assert_eq!(header["torch_version"], "2.8.0+cpu");
    assert_eq!(header["transformers_version"], "4.51.3");
    assert_eq!(
        header["cpu_affinity"].as_array().unwrap().len(),
        count(&worker["effective"]["available_cpus"]) as usize
    );
    let order = if index == 1 {
        STATES
    } else {
        ["baseline", "sham", "zeroed", "restored"]
    };
    assert_eq!(header["order"], json!(order));

    let states = weight_metadata(&header);
    assert_eq!(states["baseline"], states["restored"]);
    assert_eq!(states["baseline"]["changed"], 0);
    assert_eq!(states["baseline"]["edit_l2"], 0.0);
    for state in ["zeroed", "sham"] {
        assert_eq!(states[state]["changed"], header["projection_elements"]);
        assert_ne!(states[state]["sha256"], states["baseline"]["sha256"]);
        assert!(number(&states[state]["edit_l2"]) > 0.0);
    }
    assert_ne!(states["zeroed"]["sha256"], states["sham"]["sha256"]);
    assert_eq!(states["zeroed"]["all_zero"], true);
    assert_eq!(states["sham"]["all_zero"], false);
    let zeros = vec![0; count(&header["projection_bytes"]) as usize];
    assert_eq!(states["zeroed"]["sha256"], digest(&zeros));
    let norm_ratio = number(&states["zeroed"]["edit_l2"]) / number(&states["sham"]["edit_l2"]);
    assert!((norm_ratio - 1.0).abs() <= TOLERANCE);

    let rows: Vec<_> = rows.collect();
    assert_eq!(rows.len(), array(&shard["cases"]).len());
    let mut forward_wall = 0_u64;
    let mut forward_cpu = 0_u64;
    let mut max_restore_bpb: f64 = 0.0;
    let mut costs = Map::new();
    for state in STATES {
        let mut wall = 0_u64;
        let mut cpu = 0_u64;
        let mut calls = 0;
        let mut prefix_wall = 0_u64;
        let mut prefix_cpu = 0_u64;
        for (row, case) in rows.iter().zip(array(&shard["cases"])) {
            for key in ["id", "prefix_bytes", "prefix_sha256", "suffix_sha256"] {
                assert_eq!(row[key], case[key], "case field {key}");
            }
            assert_eq!(
                count(&row["suffix_bytes"]),
                count(&case["prefix_bytes"]) - count(&case["cuts"][1])
            );
            let tokens = &row["token_counts"];
            assert_eq!(tokens["intact"], tokens["rotated"]);
            assert_eq!(
                count(&tokens["intact"]),
                count(&tokens["suffix"]) + count(&row["context_tokens"])
            );
            assert_ne!(
                row["token_sha256"]["intact"],
                row["token_sha256"]["rotated"]
            );
            let same_tokens = row["token_sha256"]["intact"] == row["token_sha256"]["original"];
            let expected = if same_tokens {
                &["intact", "rotated"][..]
            } else {
                &["intact", "rotated", "canonical"][..]
            };
            let observations = array(&row["scores"][state]["calls"]);
            assert_eq!(observations.len(), expected.len());
            for (call, condition) in observations.iter().zip(expected) {
                assert_eq!(call["condition"], *condition);
                let token_kind = if *condition == "canonical" {
                    "original"
                } else {
                    *condition
                };
                assert_eq!(call["positions"], tokens[token_kind]);
                assert!((1..=1024).contains(&count(&call["positions"])));
                let wall_ns = count(&call["wall_ns"]);
                let cpu_ns = count(&call["process_cpu_ns"]);
                assert!(wall_ns > 0 && cpu_ns > 0);
                wall += wall_ns;
                cpu += cpu_ns;
                let measures_prefix =
                    (same_tokens && *condition == "intact") || *condition == "canonical";
                if measures_prefix {
                    prefix_wall += wall_ns;
                    prefix_cpu += cpu_ns;
                }
            }
            for metric in METRICS {
                let current = state_score(row, state, metric);
                assert!(current > 0.0);
                if state == "restored" {
                    let error = (current - state_score(row, "baseline", metric)).abs();
                    assert!(
                        error <= TOLERANCE,
                        "restoration changed {metric} on {}",
                        row["id"]
                    );
                    max_restore_bpb = max_restore_bpb.max(error);
                }
            }
            calls += observations.len();
        }
        forward_wall += wall;
        forward_cpu += cpu;
        costs.insert(state.to_owned(), json!({"calls": calls, "forward_wall_ns": wall,
            "forward_process_cpu_ns": cpu, "prefix_forward_wall_ns": prefix_wall,
            "prefix_forward_process_cpu_ns": prefix_cpu, "update_wall_ns": header["states"][state]["update_wall_ns"]}));
    }
    let sandbox = count(&identity["sandbox_wall_ns"]);
    assert!(forward_wall + count(&header["load_wall_ns"]) <= sandbox);
    let metrics = json!({
        "name": name, "shard": index, "receipt_sha256": worker_file.digest, "identity_sha256": identity_file.digest,
        "predictions_sha256": predictions.digest, "input_sha256": identity["input_sha256"],
        "backend": identity["backend"], "model_file_bytes": identity["checkpoint_weights_bytes"],
        "worker_seconds": elapsed, "worker_peak_bytes": memory, "sandbox_wall_ns": sandbox,
        "forward_wall_ns": forward_wall, "forward_process_cpu_ns": forward_cpu,
        "load_wall_ns": header["load_wall_ns"], "max_restore_error_bpb": max_restore_bpb,
        "worker_kernel": worker["kernel"], "costs_by_state": costs,
    });
    (header, rows, metrics)
}

fn verify_stored_tensor(checkpoint: &Path, model: &Model, header: &Value) {
    let mut input = fs::File::open(checkpoint.join("model.safetensors")).unwrap();
    let mut length = [0_u8; 8];
    input.read_exact(&mut length).unwrap();
    let length = u64::from_le_bytes(length);
    assert!(
        (1..=1_000_000).contains(&length),
        "bounded Safetensors header"
    );
    let mut metadata = vec![0; length as usize];
    input.read_exact(&mut metadata).unwrap();
    let tensors: Value = serde_json::from_slice(&metadata).unwrap();
    let tensor = &tensors[model.stored_tensor];
    assert_eq!(tensor["shape"], header["shape"]);
    assert_eq!(tensor["dtype"], "F32");
    let offsets = array(&tensor["data_offsets"]);
    assert_eq!(offsets.len(), 2);
    let start = count(&offsets[0]);
    let end = count(&offsets[1]);
    assert_eq!(end - start, count(&header["projection_bytes"]));
    input.seek(SeekFrom::Start(8 + length + start)).unwrap();
    let mut original = vec![0; (end - start) as usize];
    input.read_exact(&mut original).unwrap();
    assert_eq!(header["states"]["baseline"]["sha256"], digest(&original));
    let width = model.width as usize;
    let matrix: Vec<_> = original
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
        .collect();
    let mut sham = Sha256::new();
    for row in 0..768 {
        for column in 0..width {
            let prior_row = (row + 767) % 768;
            let prior_column = (column + width - 1) % width;
            let source = matrix[prior_row * width + prior_column];
            let perturbation = if (row + column) % 2 == 0 {
                source
            } else {
                -source
            };
            sham.update((matrix[row * width + column] + perturbation).to_le_bytes());
        }
    }
    assert_eq!(
        header["states"]["sham"]["sha256"],
        format!("{:x}", sham.finalize())
    );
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

fn report_model(archive: &Path, manifest: &Value, model: &Model, checkpoint: &Path) -> Value {
    let shards = array(&manifest["shards"]);
    let (header, one, cost_one) = run(archive, model, &format!("{}-1", model.tag), 1, &shards[0]);
    let (header_two, two, cost_two) =
        run(archive, model, &format!("{}-2", model.tag), 2, &shards[1]);
    let (replay_header, replay, replay_cost) = run(
        archive,
        model,
        &format!("{}-replay", model.tag),
        1,
        &shards[0],
    );
    verify_stored_tensor(checkpoint, model, &header);
    assert_eq!(weight_metadata(&header), weight_metadata(&header_two));
    assert_eq!(weight_metadata(&header), weight_metadata(&replay_header));
    let mut replay_error: f64 = 0.0;
    for (original, repeated) in one.iter().zip(&replay) {
        for key in ["id", "token_counts", "token_sha256", "context_tokens"] {
            assert_eq!(original[key], repeated[key]);
        }
        for state in STATES {
            for metric in METRICS {
                let difference = (state_score(original, state, metric)
                    - state_score(repeated, state, metric))
                .abs();
                replay_error = replay_error.max(difference);
                assert!(
                    difference <= TOLERANCE,
                    "new-process replay changed {metric} on {}",
                    original["id"]
                );
            }
        }
    }
    let rows: Vec<_> = one.into_iter().chain(two).collect();
    let per_case: Vec<_> = rows.iter().map(|row| {
        let profile: Vec<_> = STATES.iter().map(|state| {
            let intact = state_score(row, state, "intact_suffix_nats");
            let rotated = state_score(row, state, "rotated_suffix_nats");
            json!({"prefix_bpb": state_score(row, state, "prefix_nats"), "intact_suffix_bpb": intact,
                   "rotated_suffix_bpb": rotated, "context_benefit_bpb": rotated - intact})
        }).collect();
        json!({
            "id": row["id"], "prefix_bytes": row["prefix_bytes"], "suffix_bytes": row["suffix_bytes"],
            "token_counts": row["token_counts"], "states": STATES.into_iter().map(str::to_owned).zip(profile.iter().cloned()).collect::<Map<_,_>>(),
            "zeroed_minus_baseline_bpb": number(&profile[1]["prefix_bpb"]) - number(&profile[0]["prefix_bpb"]),
            "sham_minus_baseline_bpb": number(&profile[2]["prefix_bpb"]) - number(&profile[0]["prefix_bpb"]),
            "zeroed_minus_sham_bpb": number(&profile[1]["prefix_bpb"]) - number(&profile[2]["prefix_bpb"]),
            "baseline_minus_zeroed_context_bpb": number(&profile[0]["context_benefit_bpb"]) - number(&profile[1]["context_benefit_bpb"]),
            "baseline_minus_sham_context_bpb": number(&profile[0]["context_benefit_bpb"]) - number(&profile[2]["context_benefit_bpb"]),
        })
    }).collect();
    let weighted = |state, metric| {
        let nats = rows
            .iter()
            .map(|row| number(&row["scores"][state][metric]))
            .sum();
        let bytes = rows.iter().map(|row| metric_bytes(row, metric)).sum();
        bpb(nats, bytes)
    };
    let weighted_states: Map<_, _> = STATES.into_iter().map(|state| {
        let intact = weighted(state, "intact_suffix_nats");
        let rotated = weighted(state, "rotated_suffix_nats");
        (state.to_owned(), json!({"prefix_bpb": weighted(state, "prefix_nats"),
            "intact_suffix_bpb": intact, "rotated_suffix_bpb": rotated, "context_benefit_bpb": rotated - intact}))
    }).collect();
    let mut comparisons = Map::new();
    for (key, first, second, metric) in [
        (
            "zeroed_minus_baseline_bpb",
            "zeroed",
            "baseline",
            "prefix_bpb",
        ),
        ("sham_minus_baseline_bpb", "sham", "baseline", "prefix_bpb"),
        ("zeroed_minus_sham_bpb", "zeroed", "sham", "prefix_bpb"),
        (
            "baseline_minus_zeroed_context_bpb",
            "baseline",
            "zeroed",
            "context_benefit_bpb",
        ),
        (
            "baseline_minus_sham_context_bpb",
            "baseline",
            "sham",
            "context_benefit_bpb",
        ),
    ] {
        let delta =
            number(&weighted_states[first][metric]) - number(&weighted_states[second][metric]);
        let directions = signs(per_case.iter().map(|row| number(&row[key])));
        let passes = (key == "zeroed_minus_baseline_bpb" || key == "zeroed_minus_sham_bpb")
            .then_some(delta > 0.0 && directions[0] >= 6);
        comparisons.insert(
            key.to_owned(),
            json!({"weighted_delta_bpb": delta, "positive_tied_negative": directions,
             "prespecified_criterion_passed": passes}),
        );
    }
    let context_signs: Map<_, _> = STATES
        .into_iter()
        .map(|state| {
            let directions = signs(
                per_case
                    .iter()
                    .map(|row| number(&row["states"][state]["context_benefit_bpb"])),
            );
            (state.to_owned(), json!(directions))
        })
        .collect();
    let prefix_bytes: u64 = rows.iter().map(|row| count(&row["prefix_bytes"])).sum();
    let suffix_bytes: u64 = rows.iter().map(|row| count(&row["suffix_bytes"])).sum();
    let prefix_tokens: u64 = rows
        .iter()
        .map(|row| count(&row["token_counts"]["original"]))
        .sum();
    let suffix_tokens: u64 = rows
        .iter()
        .map(|row| count(&row["token_counts"]["suffix"]))
        .sum();
    json!({
        "denominators": {"articles": rows.len(), "prefix_bytes": prefix_bytes, "suffix_bytes": suffix_bytes,
                         "prefix_tokens": prefix_tokens, "suffix_tokens": suffix_tokens},
        "context_rotation_positive_tied_negative": context_signs,
        "checkpoint_revision": model.revision, "checkpoint_weights_sha256": model.weights,
        "stored_projection": model.stored_tensor, "runtime_projection": header["projection"],
        "projection_shape": header["shape"],
        "projection_bytes": header["projection_bytes"], "model_parameters": header["model_parameters"],
        "projection_states": weight_metadata(&header), "runs": [cost_one, cost_two, replay_cost],
        "max_replay_error_bpb": replay_error, "weighted_states": weighted_states,
        "paired_comparisons": comparisons, "cases": per_case,
    })
}

fn main() {
    let mut arguments = env::args_os().skip(1);
    let archive = PathBuf::from(arguments.next().expect("archive path"));
    let manifest_file = File::read(Path::new(
        &arguments.next().expect("tracked fixture manifest"),
    ));
    assert_eq!(
        manifest_file.digest,
        File::read(&archive.join("inputs.json")).digest
    );
    let manifest = manifest_file.json();
    verify_fixture(&archive, &manifest);
    let checkpoints = [
        PathBuf::from(arguments.next().expect("GPT-2 checkpoint")),
        PathBuf::from(arguments.next().expect("Mamba checkpoint")),
    ];
    let models: Map<_, _> = MODELS
        .iter()
        .zip(checkpoints)
        .map(|(model, checkpoint)| {
            (
                model.key.to_owned(),
                report_model(&archive, &manifest, model, &checkpoint),
            )
        })
        .collect();
    let gpt2 = &models["gpt2"];
    let mamba = &models["mamba-130m"];
    let score = |model: &Value| number(&model["weighted_states"]["baseline"]["prefix_bpb"]);
    let per_case_gaps: Vec<_> = array(&gpt2["cases"]).iter().zip(array(&mamba["cases"])).map(|(gpt, mam)| {
        for evidence in ["id", "prefix_bytes", "suffix_bytes"] {
            assert_eq!(gpt[evidence], mam[evidence]);
        }
        json!({"id": gpt["id"], "gpt2_minus_mamba_baseline_bpb":
            number(&gpt["states"]["baseline"]["prefix_bpb"]) - number(&mam["states"]["baseline"]["prefix_bpb"])})
    }).collect();
    let result = json!({
        "protocol_commit": PROTOCOL, "candidate_commit": CANDIDATE, "fixture_manifest_sha256": manifest_file.digest,
        "verifier_source_sha256": digest(include_bytes!("main.rs")),
        "verifier_cargo_lock_sha256": digest(include_bytes!("../Cargo.lock")),
        "gpt2_minus_mamba_weighted_baseline_bpb": score(gpt2) - score(mamba),
        "gpt2_minus_mamba_positive_tied_negative": signs(per_case_gaps.iter().map(|row| number(&row["gpt2_minus_mamba_baseline_bpb"]))),
        "between_release_cases": per_case_gaps, "models": models,
    });
    println!("{}", serde_json::to_string_pretty(&result).unwrap());
}
