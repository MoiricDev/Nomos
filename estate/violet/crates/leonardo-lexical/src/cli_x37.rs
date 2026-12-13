//! Study X-37 CLI subcommands: `export-train-flywheel` and `gate-check-single`.

use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use leonardo_verify::z3_adapter::Z3Adapter;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use leonardo_lexical::benchmark::PublicPromptCase;
use leonardo_lexical::flywheel::{
    ViolationReport, build_train_flywheel, build_train_flywheel_v2, build_train_flywheel_v3,
    format_repair_prompt, gate_check_proposal,
};

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

pub fn cmd_export_train_flywheel(out: PathBuf) -> Result<()> {
    let z3 = Z3Adapter::default();
    let ds = build_train_flywheel(&z3).map_err(|e| anyhow::anyhow!(e))?;
    let repair_count = ds.contrastive_pairs.iter().filter(|p| p.is_gate_repair).count();
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    let raw = serde_json::to_vec_pretty(&ds)?;
    let digest = sha256_bytes(&raw);
    fs::write(&out, &raw)?;
    println!(
        "exported X-37 train flywheel -> {} (sha256={}) | accept={} contrastive={} gate_repairs={} | overlap dev=(id:{},prose:{}) confirm=(id:{},prose:{})",
        out.display(),
        digest,
        ds.accept_examples.len(),
        ds.contrastive_pairs.len(),
        repair_count,
        ds.overlap_audit.id_overlap_dev,
        ds.overlap_audit.prose_overlap_dev,
        ds.overlap_audit.id_overlap_confirm,
        ds.overlap_audit.prose_overlap_confirm,
    );
    Ok(())
}

pub fn cmd_export_train_flywheel_v2(out: PathBuf) -> Result<()> {
    let z3 = Z3Adapter::default();
    let ds = build_train_flywheel_v2(&z3).map_err(|e| anyhow::anyhow!(e))?;
    let repair_count = ds.contrastive_pairs.iter().filter(|p| p.is_gate_repair).count();
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    let raw = serde_json::to_vec_pretty(&ds)?;
    let digest = sha256_bytes(&raw);
    fs::write(&out, &raw)?;
    println!(
        "exported X-39 train flywheel v2 -> {} (sha256={}) | accept={} contrastive={} gate_repairs={} | overlap dev=(id:{},prose:{}) confirm=(id:{},prose:{})",
        out.display(),
        digest,
        ds.accept_examples.len(),
        ds.contrastive_pairs.len(),
        repair_count,
        ds.overlap_audit.id_overlap_dev,
        ds.overlap_audit.prose_overlap_dev,
        ds.overlap_audit.id_overlap_confirm,
        ds.overlap_audit.prose_overlap_confirm,
    );
    Ok(())
}

pub fn cmd_export_train_flywheel_v3(out: PathBuf) -> Result<()> {
    let z3 = Z3Adapter::default();
    let ds = build_train_flywheel_v3(&z3).map_err(|e| anyhow::anyhow!(e))?;
    let repair_count = ds.contrastive_pairs.iter().filter(|p| p.is_gate_repair).count();
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    let raw = serde_json::to_vec_pretty(&ds)?;
    let digest = sha256_bytes(&raw);
    fs::write(&out, &raw)?;
    println!(
        "exported X-43 train flywheel v3 -> {} (sha256={}) | accept={} contrastive={} gate_repairs={} | overlap dev+x41=(id:{},prose:{}) confirm+x41=(id:{},prose:{})",
        out.display(),
        digest,
        ds.accept_examples.len(),
        ds.contrastive_pairs.len(),
        repair_count,
        ds.overlap_audit.id_overlap_dev,
        ds.overlap_audit.prose_overlap_dev,
        ds.overlap_audit.id_overlap_confirm,
        ds.overlap_audit.prose_overlap_confirm,
    );
    Ok(())
}

#[derive(Deserialize)]
struct GateCheckRequest {
    case: PublicPromptCase,
    raw_output: String,
    #[serde(default = "default_model_id")]
    model_id: String,
    #[serde(default = "default_decoding_mode")]
    decoding_mode: String,
    #[serde(default)]
    latency_ms: f64,
}

fn default_model_id() -> String {
    "candidate".to_string()
}

fn default_decoding_mode() -> String {
    "constrained".to_string()
}

#[derive(Serialize)]
struct GateCheckResponse {
    #[serde(flatten)]
    report: ViolationReport,
    repair_user_prompt: String,
}

fn eval_one(req: &GateCheckRequest, z3: &Z3Adapter) -> GateCheckResponse {
    let report = gate_check_proposal(
        &req.case,
        &req.raw_output,
        &req.model_id,
        &req.decoding_mode,
        req.latency_ms,
        z3,
    );
    let repair_user_prompt = format_repair_prompt(&req.raw_output, &report);
    GateCheckResponse {
        report,
        repair_user_prompt,
    }
}

pub fn cmd_gate_check_single(request_json: Option<PathBuf>, jsonl: bool) -> Result<()> {
    let z3 = Z3Adapter::default();
    if jsonl {
        let stdin = io::stdin();
        let mut stdout = io::stdout().lock();
        for line in stdin.lock().lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let req: GateCheckRequest =
                serde_json::from_str(trimmed).context("parsing JSONL GateCheckRequest")?;
            let resp = eval_one(&req, &z3);
            serde_json::to_writer(&mut stdout, &resp)?;
            stdout.write_all(b"\n")?;
            stdout.flush()?;
        }
        return Ok(());
    }

    let raw = match request_json {
        Some(path) => fs::read_to_string(&path)
            .with_context(|| format!("reading gate-check request {}", path.display()))?,
        None => {
            let mut buf = String::new();
            io::stdin().read_to_string(&mut buf)?;
            buf
        }
    };
    if raw.trim().is_empty() {
        bail!("empty gate-check-single request");
    }
    let req: GateCheckRequest =
        serde_json::from_str(&raw).context("parsing GateCheckRequest JSON")?;
    let resp = eval_one(&req, &z3);
    println!("{}", serde_json::to_string(&resp)?);
    Ok(())
}
