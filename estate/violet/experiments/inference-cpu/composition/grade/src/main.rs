//! Join frozen blinded predictions with independently replayed native outcomes.
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
type ResultString<T> = Result<T, String>;
fn ensure(condition: bool, message: &str) -> ResultString<()> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}
fn read(path: &Path) -> ResultString<Vec<u8>> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}
fn sha(path: &Path) -> ResultString<String> {
    let output = Command::new("sha256sum")
        .arg("--")
        .arg(path)
        .output()
        .map_err(|e| e.to_string())?;
    ensure(output.status.success(), "sha256sum failed")?;
    Ok(String::from_utf8(output.stdout)
        .map_err(|e| e.to_string())?
        .split_whitespace()
        .next()
        .ok_or("empty digest")?
        .to_string())
}
fn json_file(path: &Path) -> ResultString<Value> {
    serde_json::from_slice(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}
fn json_lines(path: &Path) -> ResultString<Vec<Value>> {
    let bytes = read(path)?;
    std::str::from_utf8(&bytes)
        .map_err(|e| e.to_string())?
        .lines()
        .map(|s| serde_json::from_str(s).map_err(|e| format!("{}: {e}", path.display())))
        .collect()
}
fn string<'a>(value: &'a Value, name: &str) -> ResultString<&'a str> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string {name}"))
}
fn index(rows: Vec<Value>) -> ResultString<BTreeMap<String, Value>> {
    let mut result = BTreeMap::new();
    for row in rows {
        let id = string(&row, "id")?.to_owned();
        ensure(
            !id.is_empty() && result.insert(id, row).is_none(),
            "duplicate or empty ID",
        )?;
    }
    Ok(result)
}
fn pinned(path: &Path, expected: &str) -> ResultString<()> {
    ensure(
        sha(path)? == expected,
        &format!("unexpected digest {}", path.display()),
    )
}
fn run() -> ResultString<()> {
    let args: Vec<_> = env::args().collect();
    ensure(
        args.len() == 2,
        "usage: composition-independent-grade SOLVER_JSONL",
    )?;
    let solver = Path::new(&args[1]);
    let identity_path = solver
        .parent()
        .ok_or("missing candidate directory")?
        .join("identity.json");
    let candidate_receipt_path =
        Path::new("/data/violet/public-models/inference-cpu-01/composition-models.worker.json");
    let identity = json_file(&identity_path)?;
    let candidate_receipt = json_file(candidate_receipt_path)?;
    ensure(
        identity["output_sha256"]["solver.jsonl"] == sha(solver)?
            && identity["git_commit"] == "832e91684e621284df9143bc8d1cb5a76be75e34"
            && identity["protocol"]["sha256"]
                == "57e110f12b2820c971922a4db267d30d7835651a1d01750576f792857273f14e"
            && candidate_receipt["status"] == "passed"
            && candidate_receipt["worker_exit"] == 0
            && candidate_receipt["service_exit"] == 0
            && candidate_receipt["source_revision"] == identity["git_commit"],
        "candidate freeze or receipt mismatch",
    )?;
    let root = Path::new("/data/violet/public-models/rust-tune-01");
    let transfer = Path::new("/data/violet/composite-v1/transfer");
    let fixture = root.join("fixtures/heldout.jsonl");
    let key = root.join("fixtures/grader/key.jsonl");
    let parquet = transfer.join("raw/humanevalpack-rust.parquet");
    let qualified = transfer.join("grader/humanevalfix.jsonl");
    let qualified_public = transfer.join("public/humanevalfix.jsonl");
    let baseline = root.join("heldout-baseline/predictions.jsonl");
    let score = root.join("native-grade/scores.json");
    let replay = root.join("native-replay/scores.json");
    let first_receipt = root.join("native-grade-worker.json");
    let second_receipt = root.join("native-replay-worker.json");
    for (path, digest) in [
        (
            &fixture,
            "646fa0c2dd3c18cda02c41f6c9c941876e0a7ada76196204e1e934ebe7df22f8",
        ),
        (
            &key,
            "8ef11eed6239101e5fd4538f0b4ea01307e99e79804e2136acff52176c4db86e",
        ),
        (
            &parquet,
            "02570ed6a11d8801d26a9aae0db87cdc0fc6f4a7eb68adb3a9e37fb4f752da57",
        ),
        (
            &qualified_public,
            "6dbabd2dc5fbe1d49e4ebdffa4cce029b59e25c2ccf4dd194def0b05089effdd",
        ),
        (
            &baseline,
            "ba1b58be2c689047d090e83018401b6a6ffdb418b92251f2a7def9b729102849",
        ),
        (
            &score,
            "bbddcf198dcaab3d92b910344f8a3350da243bb1b5ebc876f078fc9d50762df8",
        ),
        (
            &replay,
            "bbddcf198dcaab3d92b910344f8a3350da243bb1b5ebc876f078fc9d50762df8",
        ),
    ] {
        pinned(path, digest)?;
    }
    for path in [&first_receipt, &second_receipt] {
        let receipt = json_file(path)?;
        ensure(
            receipt["status"] == "passed"
                && receipt["worker_exit"] == 0
                && receipt["service_exit"] == 0
                && receipt["source_revision"] == "b19886fa5439ec8e29c85edcb4e2b90456f7eba8",
            "native control receipt mismatch",
        )?;
    }
    let question_rows = json_lines(&fixture)?;
    let answer_rows = json_lines(solver)?;
    ensure(
        question_rows
            .iter()
            .map(|r| &r["id"])
            .eq(answer_rows.iter().map(|r| &r["id"])),
        "candidate order differs from fixture",
    )?;
    let questions = index(question_rows)?;
    let answers = index(answer_rows)?;
    let prior = index(json_lines(&baseline)?)?;
    ensure(
        questions.len() == 37
            && questions.keys().eq(answers.keys())
            && questions.keys().eq(prior.keys()),
        "candidate or fixture IDs mismatch",
    )?;
    let key_rows = json_lines(&key)?;
    let mut keys = BTreeMap::new();
    for item in key_rows {
        let case = &item["case"];
        let id = string(case, "id")?.to_string();
        ensure(keys.insert(id, case.clone()).is_none(), "duplicate key")?;
    }
    ensure(questions.keys().eq(keys.keys()), "key IDs mismatch")?;
    let qualified_rows = json_lines(&qualified)?;
    let mut tasks = BTreeMap::new();
    for item in qualified_rows {
        let id = string(&item, "original_id")?.to_string();
        let path = PathBuf::from(string(&item, "case")?);
        ensure(
            sha(&path)? == string(&item, "case_sha256")?,
            "qualified case hash mismatch",
        )?;
        ensure(
            tasks.insert(id, json_file(&path)?).is_none(),
            "duplicate qualified task",
        )?;
    }
    let native = json_file(&score)?;
    ensure(
        native["n"] == 37
            && native["fixture_sha256"] == sha(&fixture)?
            && native["key_sha256"] == sha(&key)?,
        "native score provenance mismatch",
    )?;
    let controls = index(
        native["cases"]
            .as_array()
            .ok_or("missing native cases")?
            .clone(),
    )?;
    ensure(
        questions.keys().eq(controls.keys()),
        "native result IDs mismatch",
    )?;
    let mut agree = 0;
    let mut accepted_pass = 0;
    let mut qwen_pass = 0;
    let mut qwen_exact = 0;
    let mut dcoder_exact = 0;
    let mut dcoder_pass = 0;
    let mut oracle = 0;
    let mut both_fail = 0;
    let mut critic_wins = 0;
    let mut critic_losses = 0;
    let mut handoff_qwen_correct = 0;
    let mut handoff_qwen_wrong = 0;
    let mut ids_agreed = Vec::new();
    let mut ids_deferred = Vec::new();
    let mut disagreement_both_pass = 0;
    let mut mismatch_equivalent_pass = 0;
    for (id, question) in &questions {
        let private = &keys[id];
        let task = &private["task"];
        ensure(
            tasks.get(id) == Some(task),
            "key differs from qualified task",
        )?;
        let body = string(task, "reference")?;
        let prefix = string(task, "prefix")?;
        let target = string(private, "target")?;
        let pos = private["position"].as_u64().ok_or("missing offset")? as usize;
        let before = body.get(..pos).ok_or("invalid position")?;
        let after = body
            .get(pos + target.len()..)
            .ok_or("invalid target span")?;
        ensure(
            body.get(pos..pos + target.len()) == Some(target)
                && string(question, "prefix")? == format!("{prefix}{before}")
                && string(question, "suffix")? == after,
            "fixture reconstruction mismatch",
        )?;
        let choices = question["choices"]
            .as_array()
            .filter(|c| c.len() == 2)
            .ok_or("invalid choices")?;
        let choices: BTreeSet<_> = choices
            .iter()
            .map(|v| v.as_str().ok_or_else(|| "non-string choice".to_string()))
            .collect::<ResultString<_>>()?;
        ensure(
            choices.len() == 2 && choices.contains(target),
            "choice/target mismatch",
        )?;
        let control = &controls[id];
        let alternate = string(control, "alternate")?;
        ensure(
            control["target"] == target
                && choices.contains(alternate)
                && alternate != target
                && control["canonical_native"] == "pass"
                && matches!(
                    control["alternate_native"].as_str(),
                    Some("pass" | "test_failure" | "compile_error")
                ),
            "native control invalid",
        )?;
        let row = &answers[id];
        ensure(
            row.as_object().is_some_and(|fields| {
                fields.len() == 6
                    && ["id", "qwen", "dcoder", "action", "operator", "ranked"]
                        .iter()
                        .all(|name| fields.contains_key(*name))
            }),
            "unexpected candidate schema",
        )?;
        let q = string(row, "qwen")?;
        let d = string(row, "dcoder")?;
        ensure(
            choices.contains(q) && choices.contains(d) && prior[id]["operator"] == q,
            "operator or baseline mismatch",
        )?;
        let same = q == d;
        ensure(
            if same {
                row["action"] == "agree" && row["operator"] == q && row["ranked"] == json!([q])
            } else {
                row["action"] == "test_both"
                    && row["operator"].is_null()
                    && row["ranked"] == json!([q, d])
            },
            "composition action mismatch",
        )?;
        let pass = |op: &str| {
            if op == target {
                true
            } else {
                control["alternate_native"] == "pass"
            }
        };
        let qp = pass(q);
        let dp = pass(d);
        qwen_pass += usize::from(qp);
        qwen_exact += usize::from(q == target);
        dcoder_exact += usize::from(d == target);
        dcoder_pass += usize::from(dp);
        oracle += usize::from(qp || dp);
        both_fail += usize::from(!qp && !dp);
        critic_wins += usize::from(!qp && dp);
        critic_losses += usize::from(qp && !dp);
        if same {
            agree += 1;
            accepted_pass += usize::from(qp);
            ids_agreed.push(id.clone());
        } else {
            ids_deferred.push(id.clone());
            handoff_qwen_correct += usize::from(qp);
            handoff_qwen_wrong += usize::from(!qp);
            disagreement_both_pass += usize::from(qp && dp);
            mismatch_equivalent_pass += usize::from(qp && dp);
        }
    }
    let result = json!({"schema":"violet/composition-independent-native-grade/v1","cases":37,"candidate_sha256":sha(solver)?,"candidate_identity_sha256":sha(&identity_path)?,"candidate_worker_sha256":sha(candidate_receipt_path)?,"candidate_worker_elapsed_seconds":candidate_receipt["elapsed_seconds"],"qwen_sandbox_wall_ns":identity["qwen_sandbox_wall_ns"],"dcoder_sandbox_wall_ns":identity["dcoder"]["sandbox_wall_ns"],"dcoder_forward_wall_ns":identity["dcoder"]["forward_wall_ns"],"fixture_sha256":sha(&fixture)?,"key_sha256":sha(&key)?,"raw_parquet_sha256":sha(&parquet)?,"qualified_manifest_sha256":sha(&qualified)?,"qualified_public_manifest_sha256":sha(&qualified_public)?,"native_score_sha256":sha(&score)?,"native_replay_sha256":sha(&replay)?,"native_worker_receipts":[sha(&first_receipt)?,sha(&second_receipt)?],"qwen_forced_pass":qwen_pass,"qwen_exact":qwen_exact,"dcoder_forced_pass":dcoder_pass,"dcoder_exact":dcoder_exact,"agreement":{"accepted":agree,"passed":accepted_pass,"wrong_accept":agree-accepted_pass,"selective_pass_rate":if agree>0 {Some(accepted_pass as f64/agree as f64)}else{None},"ids":ids_agreed},"deferred":{"count":37-agree,"qwen_would_pass":handoff_qwen_correct,"qwen_would_fail":handoff_qwen_wrong,"critic_would_pass":critic_wins+disagreement_both_pass,"both_operators_pass_tests":disagreement_both_pass,"ids":ids_deferred},"qwen_failure_capture_fraction":if 37>qwen_pass {Some(handoff_qwen_wrong as f64/(37-qwen_pass) as f64)}else{None},"coverage_matched_random_expected_pass_fraction":qwen_pass as f64/37.0,"critic_wins":critic_wins,"critic_losses":critic_losses,"both_fail":both_fail,"mismatched_both_pass":mismatch_equivalent_pass,"retrospective_oracle_union_pass":oracle,"all_defer":{"accepted":0,"passed":0,"selective_pass_rate":null},"limitations":"Retrospective union is not a deployed decision. Deferred cases remain unresolved. The public tests may not distinguish semantically inequivalent programs."});
    println!(
        "{}",
        serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?
    );
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("grading failed: {e}");
            ExitCode::FAILURE
        }
    }
}
