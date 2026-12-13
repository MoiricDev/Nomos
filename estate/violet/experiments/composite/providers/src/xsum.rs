use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

use crate::{
    Error, ProviderResult, digest, json_bytes, ledger, packet::LUNA_EFFORT, packet::LUNA_MODEL,
    read, transport,
};

const ARCHIVE: &str = "/data/violet/public-models/module-survey-01/provider";
const STAGE: &str = "x26-xsum";
const CASES: usize = 16;
const CONCURRENCY: usize = 4;
const INPUT_SHA256: &str = "1bc346b6a1f7d6265bcac516c286a14c8e2a4b6458e4d220f93d738e75f37d69";
const PROTOCOL_REVISION: &str = "30c43073a95255e9f2cbc4db2b6d875ed65a5c52";
const PROTOCOL_SHA256: &str = "2442252d6ebe844e947b8a4e2cd1ada762f22e3a6dae44ecb0b31865b6eed7cc";
const INSTRUCTION: &str = "Write one short, news-style English sentence summarizing the article below. Use only information present in the article.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    case: Article,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Article {
    #[serde(rename = "kind")]
    _kind: ArticleKind,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ArticleKind {
    Article,
}

fn schema() -> Value {
    json!({"type":"object", "properties":{"text":{"type":"string"}},
        "required":["text"], "additionalProperties":false})
}

pub fn behavior() -> Value {
    json!({"schema":"violet/x26-luna-xsum-behavior/v1", "stage":STAGE,
        "protocol_revision":PROTOCOL_REVISION, "protocol_sha256":PROTOCOL_SHA256,
        "public_projection_sha256":INPUT_SHA256, "cases":CASES, "concurrency":CONCURRENCY,
        "model":LUNA_MODEL, "effort":LUNA_EFFORT, "attempts_per_id":1,
        "prompt_template":format!("{INSTRUCTION}\n\n{{projected_article_text}}"),
        "output_schema":schema(), "output_parser":"exact object with one string field text; preserve its bytes",
        "failure_prediction":"empty string", "isolation":transport::isolation_contract(LUNA_MODEL,LUNA_EFFORT)})
}

fn rows(input: &Path) -> ProviderResult<Vec<(String, Row)>> {
    let bytes = read(input, 128 * 1024)?;
    if digest(&bytes) != INPUT_SHA256 {
        return Err(Error("xsum_projection_digest_mismatch"));
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| Error("xsum_projection_invalid"))?;
    let mut ids = HashSet::new();
    let rows = text
        .lines()
        .map(|line| {
            let row: Row =
                serde_json::from_str(line).map_err(|_| Error("xsum_projection_invalid"))?;
            if row.id.len() != 8
                || !row.id.bytes().all(|byte| byte.is_ascii_digit())
                || !ids.insert(row.id.clone())
                || row.case.text.trim().is_empty()
            {
                return Err(Error("xsum_projection_invalid"));
            }
            Ok((digest(line.as_bytes()), row))
        })
        .collect::<ProviderResult<Vec<_>>>()?;
    if rows.len() != CASES {
        return Err(Error("xsum_projection_wrong_size"));
    }
    Ok(rows)
}

pub fn validate(input: &Path) -> ProviderResult<()> {
    let rows = rows(input)?;
    transport::check_frozen_cli_version()?;
    println!(
        "Validated {} pinned XSum public cases and CLI version",
        rows.len()
    );
    Ok(())
}

struct Run<'a> {
    archive: &'a Path,
    behavior_sha256: &'a str,
    launch_sha256: &'a str,
    cache_only: bool,
}

impl Run<'_> {
    fn attempt(&self, index: usize, row_sha256: &str, row: &Row) -> ProviderResult<Value> {
        let prompt = format!("{INSTRUCTION}\n\n{}", row.case.text);
        let identity = json!({"id":row.id, "stage":STAGE, "case_ordinal":index + 1,
            "behavior_sha256":self.behavior_sha256, "launch_sha256":self.launch_sha256,
            "row_sha256":row_sha256, "article_sha256":digest(row.case.text.as_bytes()),
            "prompt_sha256":digest(prompt.as_bytes()), "model":LUNA_MODEL, "effort":LUNA_EFFORT});
        let case = ledger::CaseLedger::open(self.archive, STAGE, &row.id)?;
        if let Some(prior) = case.existing(&identity)? {
            return Ok(prior);
        }
        if self.cache_only {
            return Err(Error("xsum_frozen_attempt_missing"));
        }

        // The pinned 16-row input fixes the budget. A case lock and durable reservation prevent retries.
        let mut receipt = case.reserve(identity, None)?;
        let started = Instant::now();
        let mut observed = transport::Observation::default();
        let prediction = transport::Prepared::new(&schema(), LUNA_MODEL, LUNA_EFFORT)
            .and_then(|request| request.call_observed(&prompt, &mut observed))
            .and_then(|response| {
                response
                    .result
                    .as_object()
                    .filter(|object| object.len() == 1)
                    .and_then(|object| object.get("text"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or(Error("result_schema_mismatch"))
            });
        receipt["elapsed_ms"] = json!(started.elapsed().as_millis());
        receipt["thread_id"] = json!(observed.id);
        receipt["usage"] = json!(observed.usage);
        receipt["billing"] = Value::Null;
        match prediction {
            Ok(text) => {
                receipt["status"] = json!("completed");
                receipt["empty_model_output"] = json!(text.trim().is_empty());
                receipt["result"] = json!({"text":text});
            }
            Err(Error(code)) => {
                receipt["status"] = json!("failed");
                receipt["error"] = json!(code);
            }
        }
        case.complete(&mut receipt)?;
        Ok(receipt)
    }
}

pub fn run(input: &Path) -> ProviderResult<()> {
    let rows = rows(input)?;
    transport::check_frozen_cli_version()?;
    let archive = Path::new(ARCHIVE);
    let predictions_path = archive.join("predictions.jsonl");
    let lock = ledger::OutputLock::acquire(archive, &predictions_path)?;
    let behavior = json_bytes(&behavior());
    let launch = read(&archive.join("launch.json"), 16 * 1024)?;
    let launch_data: Value =
        serde_json::from_slice(&launch).map_err(|_| Error("xsum_launch_invalid"))?;
    let running_binary = std::env::current_exe().map_err(|_| Error("xsum_binary_unavailable"))?;
    if launch_data["binary_sha256"] != digest(&read(&running_binary, 64 * 1024 * 1024)?)
        || launch_data["public_projection_sha256"] != INPUT_SHA256
        || launch_data["protocol_revision"] != PROTOCOL_REVISION
        || launch_data["protocol_sha256"] != PROTOCOL_SHA256
        || launch_data["behavior_sha256"] != digest(&behavior)
    {
        return Err(Error("xsum_launch_mismatch"));
    }
    ledger::output(&archive.join("behavior.json"), &behavior)?;
    let run = Run {
        archive,
        behavior_sha256: &digest(&behavior),
        launch_sha256: &digest(&launch),
        cache_only: lock.existing,
    };

    let mut predictions = Vec::new();
    let mut attempts = Vec::new();
    let mut completed = 0;
    let mut model_empty = 0;
    for (group_index, group) in rows.chunks(CONCURRENCY).enumerate() {
        let receipts = std::thread::scope(|threads| {
            group
                .iter()
                .enumerate()
                .map(|(offset, (row_sha256, row))| {
                    let run = &run;
                    let index = group_index * CONCURRENCY + offset;
                    threads.spawn(move || run.attempt(index, row_sha256, row))
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|worker| worker.join().map_err(|_| Error("xsum_worker_panicked"))?)
                .collect::<ProviderResult<Vec<_>>>()
        })?;
        for receipt in receipts {
            let text = if receipt["status"] == "completed" {
                completed += 1;
                let text = receipt["result"]["text"]
                    .as_str()
                    .ok_or(Error("xsum_receipt_invalid"))?;
                model_empty += usize::from(text.trim().is_empty());
                text
            } else {
                ""
            };
            predictions.extend(json_bytes(
                &json!({"id":receipt["id"], "prediction":{"kind":"summary", "text":text}}),
            ));
            attempts.extend(json_bytes(&receipt));
        }
    }

    ledger::output(&archive.join("attempts.jsonl"), &attempts)?;
    ledger::output(&predictions_path, &predictions)?;
    let manifest = json!({"schema":"violet/x26-luna-xsum-result/v1",
        "behavior_sha256":run.behavior_sha256, "launch_sha256":run.launch_sha256,
        "public_projection_sha256":INPUT_SHA256, "predictions_sha256":digest(&predictions),
        "attempts_sha256":digest(&attempts), "cases":CASES, "completed":completed,
        "model_empty":model_empty, "failed_or_interrupted":CASES-completed});
    ledger::output(&archive.join("manifest.json"), &json_bytes(&manifest))?;
    println!("{manifest}");
    Ok(())
}
