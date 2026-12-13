//! Pure-Rust WSI/PSQC Safetensors + UQFF Integrity Gate (`wsp-audit`):
//! diffs against Stage-1 parent `W_stage1` (not historical `x39`), verifies pinned `donor_sha256`,
//! checks BF16 `Q8_0` block metrics and distinct `.uqff` artifacts, and reports full + orthogonal reconstruction error.
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use safetensors::Dtype as StDtype;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sys_metrics::sha256_file;
use crate::wsp::operator::WspReceipt;
use crate::wsp::recon::{ReconAccum, accumulate_q8_recon, finalize_recon_metrics};
use crate::wsp::{
    StReader, compute_q8_tensor_stats, parse_linear_layer_weight, round4, safe_q8_retention,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WspAuditReport {
    pub schema: String,
    pub passed: bool,
    pub reasons: Vec<String>,
    pub base_merged_dir: String,
    pub stage1_merged_dir: String,
    pub wsp_merged_dir: String,
    pub base_weights_sha256: String,
    pub stage1_weights_sha256: String,
    pub wsp_weights_sha256: String,
    pub donor_weights_sha256: Option<String>,
    pub expected_donor_sha256: Option<String>,
    pub base_uqff_sha256: String,
    pub wsp_uqff_sha256: String,
    pub total_blocks: usize,
    pub changed_blocks: usize,
    pub inflated_blocks: usize,
    pub max_block_inflation: f64,
    pub q8_signal_retention: f64,
    pub full_reconstruction_error: f64,
    pub full_reconstruction_rel_error: f64,
    pub orthogonal_reconstruction_error: f64,
    pub delta_orthogonal_error: f64,
    pub max_inflation_limit: f64,
    pub min_retention_limit: f64,
    pub receipt_valid: bool,
}

fn check_uqff_pair(base_uqff: &Path, wsp_uqff: &Path, reasons: &mut Vec<String>) -> (String, String) {
    let hash_one = |p: &Path, label: &str, reasons: &mut Vec<String>| -> String {
        match fs::metadata(p) {
            Ok(m) if m.is_file() && m.len() > 0 => sha256_file(p).unwrap_or_else(|e| {
                reasons.push(format!("failed hashing {label}: {e}"));
                String::new()
            }),
            _ => {
                reasons.push(format!("{label} missing or empty: {}", p.display()));
                String::new()
            }
        }
    };
    let base_sha = hash_one(base_uqff, "base_uqff", reasons);
    let wsp_sha = hash_one(wsp_uqff, "wsp_uqff", reasons);
    if !base_sha.is_empty() && !wsp_sha.is_empty() && base_sha == wsp_sha {
        reasons.push("base_uqff and wsp_uqff have identical SHA-256 (no effective quantization change)".into());
    }
    (base_sha, wsp_sha)
}

fn check_receipt_and_lineage(
    wsp_dir: &Path,
    base_sha: &str,
    wsp_sha: &str,
    stage1_override: Option<&Path>,
    expected_donor_sha256: Option<&str>,
    reasons: &mut Vec<String>,
) -> (bool, Option<WspReceipt>, Option<PathBuf>) {
    let rcpt_path = wsp_dir.join("wsp_receipt.json");
    let raw = match fs::read_to_string(&rcpt_path) {
        Ok(s) => s,
        Err(e) => {
            reasons.push(format!("missing wsp_receipt.json ({}): {e}", rcpt_path.display()));
            return (false, None, stage1_override.map(Path::to_path_buf));
        }
    };
    let rcpt: WspReceipt = match serde_json::from_str(&raw) {
        Ok(r) => r,
        Err(e) => {
            reasons.push(format!("invalid wsp_receipt.json: {e}"));
            return (false, None, stage1_override.map(Path::to_path_buf));
        }
    };
    let mut ok = true;
    if rcpt.out_weights_sha256 != wsp_sha {
        reasons.push(format!("wsp_receipt out_weights_sha256 mismatch: {} != {wsp_sha}", rcpt.out_weights_sha256));
        ok = false;
    }
    if rcpt.parent_weights_sha256 != base_sha {
        reasons.push(format!("wsp_receipt parent_weights_sha256 mismatch: {} != {base_sha}", rcpt.parent_weights_sha256));
        ok = false;
    }
    let parent_st = Path::new(&rcpt.parent_dir).join("model.safetensors");
    match sha256_file(&parent_st) {
        Ok(s) if s == base_sha => {}
        Ok(s) => {
            reasons.push(format!("rollback parent_dir weights mismatch: {s} != {base_sha}"));
            ok = false;
        }
        Err(e) => {
            reasons.push(format!("rollback parent_dir unreadable ({}): {e}", parent_st.display()));
            ok = false;
        }
    }
    let resolved_stage1 = stage1_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(&rcpt.tuned_dir));
    let stage1_st = resolved_stage1.join("model.safetensors");
    match sha256_file(&stage1_st) {
        Ok(s) if s == rcpt.tuned_weights_sha256 => {}
        Ok(s) => {
            reasons.push(format!("Stage-1 W_stage1 weights mismatch: {s} != {}", rcpt.tuned_weights_sha256));
            ok = false;
        }
        Err(e) => {
            reasons.push(format!("Stage-1 W_stage1 unreadable ({}): {e}", stage1_st.display()));
            ok = false;
        }
    }
    if rcpt.donor_dir.is_some() || rcpt.donor_weights_sha256.is_some() || expected_donor_sha256.is_some() {
        match rcpt.donor_weights_sha256.as_deref() {
            Some(dsha) if dsha.len() == 64 && dsha.chars().all(|c| c.is_ascii_hexdigit()) => {
                if let Some(exp) = expected_donor_sha256 && exp != dsha {
                    reasons.push(format!("donor_sha256 mismatch: receipt {dsha} != expected {exp}"));
                    ok = false;
                }
                if let Some(ddir) = rcpt.donor_dir.as_deref() {
                    let dst = Path::new(ddir).join("model.safetensors");
                    match sha256_file(&dst) {
                        Ok(s) if s == dsha => {}
                        Ok(s) => {
                            reasons.push(format!("donor_dir weights mismatch: {s} != {dsha}"));
                            ok = false;
                        }
                        Err(e) => {
                            reasons.push(format!("donor_dir unreadable ({}): {e}", dst.display()));
                            ok = false;
                        }
                    }
                }
            }
            _ => {
                reasons.push("subspace donor used without valid pinned donor_weights_sha256 in wsp_receipt.json".into());
                ok = false;
            }
        }
    }
    let tr_path = wsp_dir.join("train_receipt.json");
    match fs::read_to_string(&tr_path).map(|s| serde_json::from_str::<Value>(&s)) {
        Ok(Ok(val)) => {
            if let Some(ms) = val.get("merged_weights_sha256").and_then(|v| v.as_str()) && ms != wsp_sha {
                reasons.push(format!("train_receipt merged_weights_sha256 mismatch: {ms} != {wsp_sha}"));
                ok = false;
            }
            if let (Some(tr_d), Some(rc_d)) = (
                val.get("donor_weights_sha256").and_then(|v| v.as_str()),
                rcpt.donor_weights_sha256.as_deref(),
            ) && tr_d != rc_d {
                reasons.push(format!("train_receipt donor_weights_sha256 mismatch: {tr_d} != {rc_d}"));
                ok = false;
            }
        }
        _ => {
            reasons.push(format!("missing or invalid train_receipt.json in {}", wsp_dir.display()));
            ok = false;
        }
    }
    (ok, Some(rcpt), Some(resolved_stage1))
}

pub fn run_wsp_audit(
    base_merged_dir: &Path,
    wsp_merged_dir: &Path,
    base_uqff: &Path,
    wsp_uqff: &Path,
    max_inflation: f64,
    min_retention: f64,
    out_json: &Path,
) -> Result<WspAuditReport> {
    run_wsp_audit_stage1(
        base_merged_dir, None, wsp_merged_dir, base_uqff, wsp_uqff,
        None, max_inflation, min_retention, out_json,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_wsp_audit_stage1(
    base_merged_dir: &Path,
    stage1_merged_dir: Option<&Path>,
    wsp_merged_dir: &Path,
    base_uqff: &Path,
    wsp_uqff: &Path,
    expected_donor_sha256: Option<&str>,
    max_inflation: f64,
    min_retention: f64,
    out_json: &Path,
) -> Result<WspAuditReport> {
    let base_st = base_merged_dir.join("model.safetensors");
    let wsp_st = wsp_merged_dir.join("model.safetensors");
    let base_weights_sha256 = sha256_file(&base_st)?;
    let wsp_weights_sha256 = sha256_file(&wsp_st)?;

    let mut reasons = Vec::new();
    let (receipt_valid, rcpt_opt, resolved_s1_opt) = check_receipt_and_lineage(
        wsp_merged_dir, &base_weights_sha256, &wsp_weights_sha256,
        stage1_merged_dir, expected_donor_sha256, &mut reasons,
    );
    let stage1_dir = resolved_s1_opt.unwrap_or_else(|| base_merged_dir.to_path_buf());
    let stage1_st = stage1_dir.join("model.safetensors");
    let stage1_weights_sha256 = if stage1_st.is_file() {
        sha256_file(&stage1_st)?
    } else {
        base_weights_sha256.clone()
    };
    let cmp_st = if stage1_st.is_file() { &stage1_st } else { &base_st };

    let mut s1_rdr = StReader::open(cmp_st)?;
    let mut wsp_rdr = StReader::open(&wsp_st)?;
    let names = s1_rdr.tensor_names();

    let (mut total_blocks, mut changed_blocks, mut inflated_blocks) = (0usize, 0usize, 0usize);
    let (mut max_inf, mut tot_delta_sq, mut tot_q8_dot) = (1.0f64, 0.0f64, 0.0f64);
    let mut non_bf16_linears = 0usize;
    let mut recon_acc = ReconAccum::default();

    for name in &names {
        if parse_linear_layer_weight(name).is_none() {
            continue;
        }
        let Some(w_info) = wsp_rdr.info(name) else {
            bail!("wsp_merged missing linear tensor `{name}`");
        };
        if w_info.dtype != StDtype::BF16 {
            non_bf16_linears += 1;
        }
        let (s1_shape, w_stage1) = s1_rdr.read_f32(name)?;
        let (w_shape, w_wsp) = wsp_rdr.read_f32(name)?;
        if s1_shape != w_shape {
            bail!("shape mismatch on `{name}`: {s1_shape:?} != {w_shape:?}");
        }
        let stats = compute_q8_tensor_stats(&w_stage1, &w_wsp)
            .with_context(|| format!("Q8 audit diff vs W_stage1 on `{name}`"))?;
        accumulate_q8_recon(&w_stage1, &w_wsp, &mut recon_acc)?;
        total_blocks += stats.total_blocks;
        changed_blocks += stats.changed_blocks;
        inflated_blocks += stats.inflated_blocks;
        max_inf = max_inf.max(stats.max_block_inflation);
        tot_delta_sq += stats.norm_delta_sq;
        tot_q8_dot += stats.q8_dot_delta;
    }

    if total_blocks == 0 {
        reasons.push("no linear weight blocks found".into());
    }
    if non_bf16_linears > 0 {
        reasons.push(format!("{non_bf16_linears} linear weights in wsp_merged are not BF16"));
    }
    if changed_blocks == 0 {
        reasons.push("changed_blocks == 0 against Stage-1 parent W_stage1 (no effective Q8_0 edit)".into());
    }
    if max_inf > max_inflation {
        reasons.push(format!("max_block_inflation {max_inf:.4} exceeds limit {max_inflation:.4}"));
    }
    let retention = safe_q8_retention(tot_q8_dot, tot_delta_sq);
    if retention < min_retention {
        reasons.push(format!("q8_signal_retention {retention:.4} below min {min_retention:.4}"));
    }

    let (base_uqff_sha256, wsp_uqff_sha256) = check_uqff_pair(base_uqff, wsp_uqff, &mut reasons);
    let recon = finalize_recon_metrics(&recon_acc, round4);

    let report = WspAuditReport {
        schema: "violet-x46-wsi-audit-v2".into(),
        passed: reasons.is_empty(),
        reasons,
        base_merged_dir: base_merged_dir.display().to_string(),
        stage1_merged_dir: stage1_dir.display().to_string(),
        wsp_merged_dir: wsp_merged_dir.display().to_string(),
        base_weights_sha256,
        stage1_weights_sha256,
        wsp_weights_sha256,
        donor_weights_sha256: rcpt_opt.and_then(|r| r.donor_weights_sha256),
        expected_donor_sha256: expected_donor_sha256.map(str::to_string),
        base_uqff_sha256,
        wsp_uqff_sha256,
        total_blocks,
        changed_blocks,
        inflated_blocks,
        max_block_inflation: round4(max_inf),
        q8_signal_retention: round4(retention),
        full_reconstruction_error: recon.full_reconstruction_error,
        full_reconstruction_rel_error: recon.full_reconstruction_rel_error,
        orthogonal_reconstruction_error: recon.orthogonal_reconstruction_error,
        delta_orthogonal_error: recon.delta_orthogonal_error,
        max_inflation_limit: max_inflation,
        min_retention_limit: min_retention,
        receipt_valid,
    };

    if let Some(parent) = out_json.parent() && !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent)?;
    }
    fs::write(out_json, serde_json::to_string_pretty(&report)? + "\n")?;
    Ok(report)
}
