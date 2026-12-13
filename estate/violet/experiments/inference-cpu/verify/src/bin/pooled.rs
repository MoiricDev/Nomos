//! Read back pooled and separate verify_native results against the frozen Sudoku reference.
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
type VerifyResult<T> = Result<T, String>;
fn check(ok: bool, s: impl Into<String>) -> VerifyResult<()> {
    if ok { Ok(()) } else { Err(s.into()) }
}
fn read_bytes(path: &Path) -> VerifyResult<Vec<u8>> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}
fn sha256(path: &Path) -> VerifyResult<String> {
    let output = Command::new("sha256sum")
        .arg("--")
        .arg(path)
        .output()
        .map_err(|e| e.to_string())?;
    check(output.status.success(), "hash failed")?;
    Ok(String::from_utf8(output.stdout)
        .map_err(|e| e.to_string())?
        .split_whitespace()
        .next()
        .ok_or("missing digest")?
        .to_string())
}
fn read_json(path: &Path) -> VerifyResult<Value> {
    serde_json::from_slice(&read_bytes(path)?).map_err(|e| format!("{}: {e}", path.display()))
}
fn read_rows(path: &Path) -> VerifyResult<Vec<Value>> {
    let data = read_bytes(path)?;
    std::str::from_utf8(&data)
        .map_err(|e| e.to_string())?
        .lines()
        .map(|s| serde_json::from_str(s).map_err(|e| format!("{}: {e}", path.display())))
        .collect()
}
fn child(path: &Path, rel: &str) -> PathBuf {
    path.join(rel)
}
fn verify_native(
    output_dir: &Path,
    expected_requests: &[Value],
    expected_predictions: &[Value],
    expected_trace: &[Value],
) -> VerifyResult<Value> {
    let predictions = child(output_dir, "native/predictions.jsonl");
    let trace = child(output_dir, "native/trace.jsonl");
    let cli = child(output_dir, "predictions.jsonl");
    let request = child(output_dir, "requests.jsonl");
    check(
        read_rows(&request)? == expected_requests,
        format!("{} request mismatch", output_dir.display()),
    )?;
    check(
        read_rows(&predictions)? == expected_predictions,
        format!("{} native prediction mismatch", output_dir.display()),
    )?;
    check(
        read_rows(&cli)? == expected_predictions,
        format!("{} CLI prediction mismatch", output_dir.display()),
    )?;
    check(
        read_rows(&trace)? == expected_trace,
        format!("{} native trace mismatch", output_dir.display()),
    )?;
    let log = String::from_utf8(read_bytes(&child(output_dir, "launcher.stdout"))?)
        .map_err(|e| e.to_string())?;
    let starts: Vec<_> = log
        .lines()
        .filter(|s| {
            s.strip_prefix("adapter-start ")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    check(
        starts.len() == 1,
        format!("{} missing unique adapter start", output_dir.display()),
    )?;
    Ok(
        json!({"directory":output_dir,"native_predictions_sha256":sha256(&predictions)?,"trace_sha256":sha256(&trace)?,"cli_predictions_sha256":sha256(&cli)?,"requests_sha256":sha256(&request)?,"launcher_start":starts[0]}),
    )
}
fn run() -> VerifyResult<()> {
    let args: Vec<_> = env::args().collect();
    check(
        args.len() == 5,
        "usage: pooled POOL_DIR ARCHIVE_DIR CASES WORKER_RECEIPT",
    )?;
    let root = Path::new(&args[1]);
    let archive = Path::new(&args[2]);
    let cases = Path::new(&args[3]);
    let worker = Path::new(&args[4]);
    let receipt = read_json(worker)?;
    check(
        receipt["status"] == "passed"
            && receipt["worker_exit"] == 0
            && receipt["service_exit"] == 0
            && receipt["elapsed_seconds"]
                .as_f64()
                .is_some_and(|v| v.is_finite() && v > 0.),
        "worker receipt not passed",
    )?;
    check(
        sha256(cases)? == "221296200a00e77deaac3c44de8b333b59734b47f87e6b26715876804936d688",
        "case digest mismatch",
    )?;
    let reference_predictions_path = child(archive, "predictions.jsonl");
    let reference_trace_path = child(archive, "trace.jsonl");
    check(
        sha256(&reference_predictions_path)?
            == "c994e9adfd1443ad216c759bcea39de4f6d5e3b8281b05c95a048b64f1268737"
            && sha256(&reference_trace_path)?
                == "3c5954db1a526426e3201d6cf2078756e2d8a6c27a83aa04c2b01f305d377fb0",
        "archived reference digest mismatch",
    )?;
    let requests = read_rows(cases)?;
    let predictions = read_rows(&reference_predictions_path)?;
    let trace = read_rows(&reference_trace_path)?;
    check(
        predictions.len() == 16 && trace.len() == 16,
        "reference count",
    )?;
    let manifest = read_json(&child(root, "pool.json"))?;
    check(
        manifest["model"] == "sudoku"
            && manifest["native_width"] == 8
            && manifest["threads"] == 4
            && manifest["input_sha256"]
                == "221296200a00e77deaac3c44de8b333b59734b47f87e6b26715876804936d688",
        "pool protocol mismatch",
    )?;
    let shards = manifest["shards"]
        .as_array()
        .filter(|x| x.len() == 2)
        .ok_or("missing shards")?;
    for (index, shard) in shards.iter().enumerate() {
        let path = child(root, &format!("shard-{index}.jsonl"));
        check(
            shard["sha256"] == sha256(&path)?
                && shard["bytes"].as_u64() == Some(read_bytes(&path)?.len() as u64)
                && read_rows(&path)?.len() == 8
                && shard["rows"] == 8,
            "shard mismatch",
        )?;
    }
    let combined = [
        read_bytes(&child(root, "shard-0.jsonl"))?,
        read_bytes(&child(root, "shard-1.jsonl"))?,
    ]
    .concat();
    check(
        combined == read_bytes(cases)?,
        "shards do not reconstruct frozen input",
    )?;
    let blocks = manifest["blocks"]
        .as_array()
        .filter(|x| x.len() == 4)
        .ok_or("missing blocks")?;
    let orders = [
        ["split", "pooled"],
        ["split", "pooled"],
        ["pooled", "split"],
        ["split", "pooled"],
    ];
    let mut runs = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        let block_dir = child(root, &format!("block-{index}"));
        let results = block["results"]
            .as_array()
            .filter(|x| x.len() == 2)
            .ok_or("missing results")?;
        check(
            block["block"] == format!("block-{index}")
                && block["warmup"] == (index == 0)
                && read_json(&child(&block_dir, "timings.json"))? == block["results"],
            "block identity/order mismatch",
        )?;
        for (arm_index, trial) in results.iter().enumerate() {
            let arm = orders[index][arm_index];
            check(trial["arm"] == arm, "trial arm/order mismatch")?;
            let wall = trial["wall_ns"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or("bad wall timing")?;
            let cpu = trial["child_cpu_seconds"]
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.)
                .ok_or("bad CPU timing")?;
            let artifacts = trial["artifacts"].as_array().ok_or("missing artifacts")?;
            check(
                artifacts.len() == if arm == "split" { 2 } else { 1 },
                "wrong process count",
            )?;
            let mut evidence = Vec::new();
            if arm == "split" {
                for index in 0..2 {
                    let path = child(&block_dir, &format!("split/{index}"));
                    evidence.push(verify_native(
                        &path,
                        &requests[index * 8..index * 8 + 8],
                        &predictions[index * 8..index * 8 + 8],
                        &trace[index * 8..index * 8 + 8],
                    )?);
                }
            } else {
                evidence.push(verify_native(
                    &child(&block_dir, "pooled/both"),
                    &requests,
                    &predictions,
                    &trace,
                )?);
            }
            for (index, e) in evidence.iter().enumerate() {
                let reported = &artifacts[index];
                check(
                    reported["requests_sha256"] == e["requests_sha256"]
                        && reported["native_predictions_sha256"] == e["native_predictions_sha256"]
                        && reported["trace_sha256"] == e["trace_sha256"]
                        && reported["predictions_sha256"] == e["cli_predictions_sha256"]
                        && reported["launcher"] == e["launcher_start"],
                    "reported artifact mismatch",
                )?;
            }
            runs.push(json!({"block":index,"warmup":index==0,"arm":arm,"wall_ns":wall,"child_cpu_seconds":cpu,"boards_per_second":16e9/(wall as f64),"artifacts":evidence}));
        }
    }
    let seed = child(root, "seed-check");
    let seed_runs = read_json(&child(&seed, "runs.json"))?;
    check(
        seed_runs.as_array().is_some_and(|args| {
            args.len() == 2 && args[0]["arm"] == "split" && args[1]["arm"] == "pooled"
        }),
        "missing seed trials",
    )?;
    let mut seed_predictions = Vec::new();
    let mut seed_traces = Vec::new();
    let mut seed_requests = Vec::new();
    for index in 0..2 {
        let attempt = child(&seed, &format!("split/{index}"));
        let pred = read_rows(&child(&attempt, "native/predictions.jsonl"))?;
        let trace = read_rows(&child(&attempt, "native/trace.jsonl"))?;
        check(
            pred.len() == 1
                && trace.len() == 1
                && pred[0]["id"] == format!("tinystories-seed-{}", 42 + index)
                && trace[0]["id"] == pred[0]["id"],
            "seed identity",
        )?;
        let request = read_rows(&child(&seed, &format!("seed-{}.jsonl", 42 + index)))?;
        verify_native(&attempt, &request, &pred, &trace)?;
        seed_requests.extend(request);
        seed_predictions.extend(pred);
        seed_traces.extend(trace);
    }
    let seed_evidence = verify_native(
        &child(&seed, "pooled/both"),
        &seed_requests,
        &seed_predictions,
        &seed_traces,
    )?;
    println!("{}",serde_json::to_string_pretty(&json!({"schema":"violet/inference-cpu-pooled-readback/v1","pool_json_sha256":sha256(&child(root,"pool.json"))?,"worker_receipt_sha256":sha256(worker)?,"worker_source_revision":receipt["source_revision"],"reference_predictions_sha256":sha256(&reference_predictions_path)?,"reference_trace_sha256":sha256(&reference_trace_path)?,"shards":shards,"runs":runs,"seed_pooled":seed_evidence})).map_err(|e|e.to_string())?);
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("verification failed: {e}");
            ExitCode::FAILURE
        }
    }
}
