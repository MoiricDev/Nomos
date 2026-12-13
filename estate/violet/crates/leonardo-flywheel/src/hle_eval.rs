//! Custody-isolated `hle-solve` evaluator for Study X-48B (`cais/hle`).
#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::eval_ladder_report::build_metron_cognitive_request;
pub use crate::hle_grade::{HleGradeReport, SplitMetric, run_hle_grade};

#[derive(Deserialize)]
pub struct HleCandidateRow {
    pub id: String,
    pub question: String,
    pub answer_type: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub raw_subject: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HlePredictionRow {
    pub id: String,
    pub answer_type: String,
    pub category: String,
    pub prediction: String,
    pub raw_output: String,
    pub abstained: bool,
    pub energy_total: f64,
    pub wall_ms: f64,
}

pub fn reject_grader_path_in_hle_solve(path: &Path) -> Result<()> {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    for bad in ["grader", "solution", "aporia/evaluation"] {
        if lower.contains(bad) {
            bail!(
                "refusing restricted `{bad}` path inside `hle-solve`: {}",
                path.display()
            );
        }
    }
    Ok(())
}

fn format_hle_prompt(row: &HleCandidateRow) -> String {
    if row.answer_type == "multipleChoice" {
        format!(
            "Question ({}): {}\n\nRespond concisely and end with `Answer: <LETTER>`.",
            row.category, row.question
        )
    } else {
        format!(
            "Question ({}): {}\n\nRespond concisely and end with `Answer: <EXACT_ANSWER>`.",
            row.category, row.question
        )
    }
}

fn extract_boxed(input: &str) -> Option<&str> {
    let start = input.rfind("\\boxed{")? + "\\boxed{".len();
    let mut depth = 1usize;
    for (idx, ch) in input[start..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(input[start..start + idx].trim());
                }
            }
            _ => {}
        }
    }
    None
}

fn clean_latex_span(input: &str) -> String {
    let trimmed = input.trim().trim_end_matches('.').trim();
    let core = extract_boxed(trimmed).unwrap_or_else(|| trimmed.trim_matches('$').trim());
    core.trim().trim_end_matches('.').trim().to_string()
}

pub fn extract_prediction(answer_type: &str, raw: &str) -> String {
    let tail = raw
        .rsplit_once("Answer:")
        .or_else(|| raw.rsplit_once("answer:"))
        .map(|(_, r)| r.trim())
        .unwrap_or_else(|| raw.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim());
    if answer_type == "multipleChoice" {
        for tok in tail.split(|c: char| !c.is_ascii_alphanumeric()) {
            let up = tok.trim().to_ascii_uppercase();
            if up.len() == 1 && up.bytes().all(|b| b.is_ascii_uppercase()) {
                return up;
            }
        }
        return tail
            .chars()
            .find(|c| c.is_ascii_alphabetic())
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_default();
    }
    clean_latex_span(tail)
}

pub fn normalize_exact(s: &str) -> String {
    clean_latex_span(s)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

#[allow(clippy::too_many_arguments)]
pub fn run_hle_solve(
    input: &Path,
    barb_bin: &Path,
    backend: &str,
    accelerator: &str,
    modernbert_dir: Option<&Path>,
    qwen_dir: Option<&Path>,
    checkpoint: Option<&Path>,
    deliberation_steps: usize,
    max_tokens: usize,
    limit: Option<usize>,
    out_path: &Path,
) -> Result<Vec<HlePredictionRow>> {
    reject_grader_path_in_hle_solve(input)?;
    let raw = fs::read_to_string(input).with_context(|| format!("reading {}", input.display()))?;
    let mut rows = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        rows.push(
            serde_json::from_str::<HleCandidateRow>(line)
                .with_context(|| format!("parsing HLE line {}", idx + 1))?,
        );
        if limit.is_some_and(|cap| rows.len() >= cap) {
            break;
        }
    }

    let mut cmd = Command::new(barb_bin);
    cmd.args(["--backend", backend, "--accelerator", accelerator, "--metron-stdio"]);
    if let Some(mb) = modernbert_dir {
        cmd.args(["--modernbert-dir", &mb.display().to_string()]);
    }
    if let Some(qw) = qwen_dir {
        cmd.args(["--qwen-dir", &qw.display().to_string()]);
    }
    if let Some(ck) = checkpoint {
        cmd.args(["--checkpoint", &ck.display().to_string()]);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = cmd
        .spawn()
        .with_context(|| format!("spawning {}", barb_bin.display()))?;
    let mut stdin = child.stdin.take().context("hle barb-infer stdin")?;
    let mut reader = BufReader::new(child.stdout.take().context("hle barb-infer stdout")?);

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let mut writer = BufWriter::new(File::create(out_path)?);
    let mut preds = Vec::with_capacity(rows.len());
    let mut resp_line = String::new();

    for row in &rows {
        let req = build_metron_cognitive_request(
            format!("hle_{}", row.id),
            "math",
            format_hle_prompt(row),
            Some(deliberation_steps.clamp(1, 32)),
            (max_tokens as u64).clamp(2, 512),
        );
        let t0 = Instant::now();
        writeln!(stdin, "{}", serde_json::to_string(&req)?)?;
        stdin.flush()?;
        resp_line.clear();
        let n = reader.read_line(&mut resp_line)?;
        let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let v: Value = if n == 0 {
            serde_json::json!({})
        } else {
            serde_json::from_str(resp_line.trim()).unwrap_or_else(|_| serde_json::json!({}))
        };
        let raw_output = v
            .pointer("/conclusion/summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let abstained = v
            .get("deliberation")
            .and_then(Value::as_str)
            .is_some_and(|d| d == "abstain");
        let energy_total = ["goal_discrepancy", "consistency", "uncertainty", "risk", "compute_cost"]
            .iter()
            .filter_map(|k| v.pointer(&format!("/energy/{k}")).and_then(Value::as_f64))
            .sum();
        let prediction = extract_prediction(&row.answer_type, &raw_output);
        let pred = HlePredictionRow {
            id: row.id.clone(),
            answer_type: row.answer_type.clone(),
            category: row.category.clone(),
            prediction,
            raw_output,
            abstained,
            energy_total,
            wall_ms,
        };
        writeln!(writer, "{}", serde_json::to_string(&pred)?)?;
        preds.push(pred);
    }
    writer.flush()?;
    drop(stdin);
    let st = child.wait()?;
    if !st.success() {
        bail!("barb-infer --metron-stdio exited {st}");
    }
    Ok(preds)
}
