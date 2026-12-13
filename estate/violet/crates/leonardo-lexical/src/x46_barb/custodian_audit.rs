//! Full overlap & canary attestation audit (`overlap_audit == 0`, `<= 350` LOC).
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::x45_study::overlap_audit::norm_prose;

pub use super::custodian_audit_sources::check_confirm_vs_custodian_disjointness;
use super::custodian_audit_sources::{
    collect_excluded_x46_sets, load_arc_ids_and_grids, load_hle_state, sha256_file, strip_tag,
};
use super::custodian1024::generate_custodian1024_worlds;
use super::x17_fresh384::generate_x17_fresh384_probes;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustodianOverlapAttestation {
    pub schema: String,
    pub train_jsonl_path: String,
    pub train_records_scanned: usize,
    pub arc_tasks_scanned: usize,
    pub arc_grids_scanned: usize,
    pub hle_status: String,
    pub hle_canaries_scanned: usize,
    pub hle_questions_scanned: usize,
    pub custodian_worlds_checked: usize,
    pub x17_probes_checked: usize,
    pub overlap_x46_excluded_splits: usize,
    pub overlap_arc_ids: usize,
    pub overlap_arc_grids: usize,
    pub overlap_hle_canaries: usize,
    pub overlap_hle_questions: usize,
    pub overlap_custodian_worlds: usize,
    pub overlap_x17_probes: usize,
    pub overlap_custodian_vs_prior_splits: usize,
    pub overlap_audit: usize,
    pub custodian_seal_sha256: Option<String>,
    pub findings: Vec<String>,
}

#[derive(Deserialize)]
struct TrainExpRow {
    record_id: String,
    study_origin: String,
    prompt_sha256: String,
    input_text: String,
    #[serde(default)]
    positive_transition: Value,
    #[serde(default)]
    negative_transition: Value,
    #[serde(default)]
    metadata: Value,
}

fn contains_arc_grid_candidate(compact: &str) -> bool {
    let b = compact.as_bytes();
    b.windows(3)
        .any(|w| w[0] == b'[' && w[1] == b'[' && w[2].is_ascii_digit())
}

fn contains_token_ci(haystack_lower: &str, targets: &BTreeSet<String>) -> Option<String> {
    for tok in haystack_lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-') {
        if tok.len() == 8 && targets.contains(tok) {
            return Some(tok.to_string());
        }
    }
    None
}

pub fn run_custodian_overlap_audit(
    train_jsonl: &Path,
    arc_dir: &Path,
    hle_receipt_json: &Path,
    custodian_dir: &Path,
    out_path: &Path,
) -> Result<CustodianOverlapAttestation> {
    let (excl_ids, excl_proses, excl_tags) = collect_excluded_x46_sets();
    let (arc_ids, arc_grids) = load_arc_ids_and_grids(arc_dir)?;
    let (hle_status, hle_canaries, hle_questions) = load_hle_state(hle_receipt_json)?;

    let cust_worlds = generate_custodian1024_worlds();
    let (mut cust_ids, mut cust_proses) = (BTreeSet::new(), BTreeSet::new());
    for w in &cust_worlds {
        cust_ids.insert(w.cluster_id.clone());
        cust_proses.insert(norm_prose(&w.rule_prose));
        cust_proses.insert(strip_tag(&w.rule_prose));
        cust_proses.insert(norm_prose(&w.pre_corr_prose));
        cust_proses.insert(strip_tag(&w.pre_corr_prose));
    }
    let x17_probes = generate_x17_fresh384_probes();
    let mut x17_sources = BTreeSet::new();
    for p in &x17_probes {
        x17_sources.insert(norm_prose(&p.anchor_rust));
        x17_sources.insert(norm_prose(&p.equiv_rust));
        x17_sources.insert(norm_prose(&p.near_miss_rust));
    }
    let prior_vs_cust = check_confirm_vs_custodian_disjointness(&cust_worlds);

    let seal_path = custodian_dir.join("grader/custodian_seal.json");
    let custodian_seal_sha256 = if seal_path.exists() {
        Some(sha256_file(&seal_path)?)
    } else {
        None
    };

    let mut cust_prompt_shas = BTreeSet::new();
    let cand_dir = custodian_dir.join("candidate");
    if cand_dir.is_dir() {
        for ent in fs::read_dir(&cand_dir)? {
            let p = ent?.path();
            if p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("prompts_custodian1024_"))
            {
                let doc: Value = serde_json::from_str(&fs::read_to_string(&p)?)?;
                if let Some(arr) = doc.get("cases").and_then(Value::as_array) {
                    for c in arr {
                        if let Some(up) = c.get("user_prompt").and_then(Value::as_str) {
                            cust_prompt_shas.insert(format!("{:x}", Sha256::digest(up.as_bytes())));
                        }
                    }
                }
            }
        }
    }

    let reader = BufReader::new(
        File::open(train_jsonl).with_context(|| format!("open {}", train_jsonl.display()))?,
    );
    let (
        mut scanned,
        mut ov_x46,
        mut ov_arc_id,
        mut ov_arc_grid,
        mut ov_hle_c,
        mut ov_hle_q,
        mut ov_cust,
        mut ov_x17,
    ) = (
        0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize,
    );
    let mut findings = Vec::new();

    for line_res in reader.lines() {
        let line = line_res?;
        if line.trim().is_empty() {
            continue;
        }
        scanned += 1;
        let row: TrainExpRow = serde_json::from_str(&line)?;
        let meta_str = row.metadata.to_string();
        let full_text = format!(
            "{} {} {} {}",
            row.input_text, row.positive_transition, row.negative_transition, meta_str
        );
        let full_lower = full_text.to_ascii_lowercase();
        let norm_in = norm_prose(&row.input_text);
        let cluster_id = row
            .metadata
            .get("cluster_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let task_id = row
            .metadata
            .get("task_id")
            .and_then(Value::as_str)
            .unwrap_or("");

        let raw_rule_str = row
            .metadata
            .get("raw_rule_prose")
            .or_else(|| row.metadata.get("source_prose"))
            .and_then(Value::as_str);
        let raw_rule = raw_rule_str.map(norm_prose).unwrap_or_default();
        let raw_rule_stripped = raw_rule_str.map(strip_tag).unwrap_or_default();

        if excl_ids.contains(cluster_id)
            || excl_ids.contains(task_id)
            || excl_proses.contains(&norm_in)
            || (!raw_rule.is_empty() && excl_proses.contains(&raw_rule))
        {
            ov_x46 += 1;
            findings.push(format!(
                "x46_excl: {} origin={}",
                row.record_id, row.study_origin
            ));
        }
        if excl_tags
            .iter()
            .any(|fn_n| row.input_text.contains(fn_n.as_str()) || meta_str.contains(fn_n.as_str()))
        {
            ov_x46 += 1;
            findings.push(format!("x46_fn_tag: {}", row.record_id));
        }
        if let Some(hit) = contains_token_ci(&full_lower, &arc_ids) {
            ov_arc_id += 1;
            findings.push(format!("arc_id({hit}): {}", row.record_id));
        }
        let compact: String = full_text
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        if contains_arc_grid_candidate(&compact)
            && arc_grids.iter().any(|g| compact.contains(g.as_str()))
        {
            ov_arc_grid += 1;
            findings.push(format!("arc_grid: {}", row.record_id));
        }
        if hle_canaries.iter().any(|c| line.contains(c.as_str()))
            || full_lower.contains("hle:3r2s:")
        {
            ov_hle_c += 1;
            findings.push(format!("hle_canary: {}", row.record_id));
        }
        if !hle_questions.is_empty()
            && (hle_questions.contains(&norm_in)
                || hle_questions.iter().any(|q| norm_in.contains(q.as_str())))
        {
            ov_hle_q += 1;
            findings.push(format!("hle_q: {}", row.record_id));
        }
        if cust_ids.contains(cluster_id)
            || cust_ids.contains(task_id)
            || cust_proses.contains(&norm_in)
            || (!raw_rule.is_empty() && cust_proses.contains(&raw_rule))
            || (!raw_rule_stripped.is_empty() && cust_proses.contains(&raw_rule_stripped))
            || cust_prompt_shas.contains(&row.prompt_sha256)
            || full_lower.contains("x47cust")
        {
            ov_cust += 1;
            findings.push(format!("custodian_overlap: {}", row.record_id));
        }
        if line.contains("x17-fresh-")
            || (full_lower.contains("probe_eval(")
                && x17_sources
                    .iter()
                    .any(|src| full_lower.contains(src.as_str())))
        {
            ov_x17 += 1;
            findings.push(format!("x17_probe: {}", row.record_id));
        }
    }

    let overlap_audit =
        ov_x46 + ov_arc_id + ov_arc_grid + ov_hle_c + ov_hle_q + ov_cust + ov_x17 + prior_vs_cust;
    let att = CustodianOverlapAttestation {
        schema: "violet-x46b-custodian-overlap-attestation-v1".into(),
        train_jsonl_path: train_jsonl.display().to_string(),
        train_records_scanned: scanned,
        arc_tasks_scanned: arc_ids.len(),
        arc_grids_scanned: arc_grids.len(),
        hle_status,
        hle_canaries_scanned: hle_canaries.len(),
        hle_questions_scanned: hle_questions.len(),
        custodian_worlds_checked: cust_worlds.len(),
        x17_probes_checked: x17_probes.len(),
        overlap_x46_excluded_splits: ov_x46,
        overlap_arc_ids: ov_arc_id,
        overlap_arc_grids: ov_arc_grid,
        overlap_hle_canaries: ov_hle_c,
        overlap_hle_questions: ov_hle_q,
        overlap_custodian_worlds: ov_cust,
        overlap_x17_probes: ov_x17,
        overlap_custodian_vs_prior_splits: prior_vs_cust,
        overlap_audit,
        custodian_seal_sha256,
        findings,
    };
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(out_path, serde_json::to_vec_pretty(&att)?)?;
    if overlap_audit != 0 {
        bail!(
            "Overlap audit FAILED (overlap_audit={overlap_audit}): {:?}",
            att.findings
        );
    }
    Ok(att)
}
