//! Study X-46/X-47 `Split::Train`-only experience harvester emitting
//! `/data/violet/barb-experiences-v0/` (`train_experiences_v0.jsonl`, `manifest.json`, `README.md`)
//! after enforcing cryptographic `overlap_audit == 0`.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::harvest_audit::{
    BarbOverlapAudit, ExperienceRecordV0, audit_experiences_zero_overlap, sha256_hex,
};
use super::harvest_disk::harvest_disk_train_artifacts;
use super::harvest_sources::harvest_crate_train_corpora;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BarbArtifactFile {
    pub filename: String,
    pub sha256: String,
    pub bytes: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BarbExperienceManifest {
    pub schema: String,
    pub dataset_version: String,
    pub split_policy: String,
    pub total_records: usize,
    pub counts_by_study: BTreeMap<String, usize>,
    pub counts_by_modality: BTreeMap<String, usize>,
    pub counts_by_verifier_label: BTreeMap<String, usize>,
    pub counts_by_negative_kind: BTreeMap<String, usize>,
    pub overlap_audit: BarbOverlapAudit,
    pub artifacts: Vec<BarbArtifactFile>,
}

fn dedup_records(raw: Vec<ExperienceRecordV0>) -> Vec<ExperienceRecordV0> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for r in raw {
        let key = sha256_hex(
            format!(
                "{}|{}|{}|{}",
                r.modality,
                r.prompt_sha256,
                r.positive_transition,
                r.negative_transition.as_deref().unwrap_or("")
            )
            .as_bytes(),
        );
        if seen.insert(key) {
            out.push(r);
        }
    }
    out
}

fn format_dataset_readme(manifest: &BarbExperienceManifest) -> String {
    let mut s = String::new();
    s.push_str("---\ntask_categories:\n- text-generation\n- feature-extraction\nlanguage:\n- en\ntags:\n- rust\n- formal-verification\n- jepa\npretty_name: BARB Experiences v0\n---\n\n");
    s.push_str("# `kmosoti/barb-experiences` (`v0`)\n\n");
    s.push_str("Strictly `Split::Train`-only state-transition, formal-spec (`H46a`, `CompactSir`, `CIR`, `LTL`), Z3/Varisat contrastive pairs, `X-17`-style 1-bit near-miss hard negatives, `Sans-I/O` train tasks, and public Exercism Rust transitions for Study `X-46`/`X-47` (`B.A.R.B. V0.2`).\n\n");
    s.push_str("## Custody & Zero-Overlap Verification\n\n");
    s.push_str(&format!("- `split_policy`: `{}`\n", manifest.split_policy));
    s.push_str(&format!("- `total_records`: `{}`\n", manifest.total_records));
    s.push_str(&format!("- `overlap_audit.all_zero`: `{}`\n", manifest.overlap_audit.all_zero));
    s.push_str("- Excluded splits checked (`== 0` overlap): `Dev`, `X41Dev`, `Confirm`, `X41Confirm`, `X44Screen`, `TrainHoldout128`, `Calib32`, `Confirm256`, `SansIO-Holdout`, `SansIO-Bench-48`, `X-02 validation/evaluator`.\n\n");
    s.push_str("## Counts by Study Origin\n\n");
    for (k, v) in &manifest.counts_by_study {
        s.push_str(&format!("- `{k}`: `{v}`\n"));
    }
    s.push_str("\n## Counts by Modality\n\n");
    for (k, v) in &manifest.counts_by_modality {
        s.push_str(&format!("- `{k}`: `{v}`\n"));
    }
    s.push_str("\n## Counts by Verifier Label\n\n");
    for (k, v) in &manifest.counts_by_verifier_label {
        s.push_str(&format!("- `{k}`: `{v}`\n"));
    }
    s
}

pub fn harvest_barb_experiences(
    data_root: Option<&Path>,
    out_dir: &Path,
    require_disk_sources: bool,
) -> Result<BarbExperienceManifest> {
    let mut raw = Vec::new();
    harvest_crate_train_corpora(data_root, &mut raw)?;
    if let Some(root) = data_root {
        harvest_disk_train_artifacts(root, require_disk_sources, &mut raw)?;
    }

    let records = dedup_records(raw);
    let audit = audit_experiences_zero_overlap(&records)?;

    let mut counts_by_study = BTreeMap::new();
    let mut counts_by_modality = BTreeMap::new();
    let mut counts_by_verifier_label = BTreeMap::new();
    let mut counts_by_negative_kind = BTreeMap::new();
    for r in &records {
        *counts_by_study.entry(r.study_origin.clone()).or_insert(0) += 1;
        *counts_by_modality.entry(r.modality.clone()).or_insert(0) += 1;
        *counts_by_verifier_label.entry(r.verifier_label.clone()).or_insert(0) += 1;
        if let Some(nk) = &r.negative_kind {
            *counts_by_negative_kind.entry(nk.clone()).or_insert(0) += 1;
        }
    }

    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let jsonl_path = out_dir.join("train_experiences_v0.jsonl");
    let mut jsonl_buf = String::with_capacity(records.len() * 512);
    for r in &records {
        jsonl_buf.push_str(&serde_json::to_string(r)?);
        jsonl_buf.push('\n');
    }
    fs::write(&jsonl_path, jsonl_buf.as_bytes())?;

    let mut manifest = BarbExperienceManifest {
        schema: "violet-barb-experiences-manifest-v0".into(),
        dataset_version: "v0".into(),
        split_policy: "strict_train_and_public_exercism_zero_eval_overlap".into(),
        total_records: records.len(),
        counts_by_study,
        counts_by_modality,
        counts_by_verifier_label,
        counts_by_negative_kind,
        overlap_audit: audit,
        artifacts: vec![BarbArtifactFile {
            filename: "train_experiences_v0.jsonl".into(),
            sha256: sha256_hex(jsonl_buf.as_bytes()),
            bytes: jsonl_buf.len(),
        }],
    };

    let readme_text = format_dataset_readme(&manifest);
    let readme_path = out_dir.join("README.md");
    fs::write(&readme_path, readme_text.as_bytes())?;
    manifest.artifacts.push(BarbArtifactFile {
        filename: "README.md".into(),
        sha256: sha256_hex(readme_text.as_bytes()),
        bytes: readme_text.len(),
    });

    let manifest_path = out_dir.join("manifest.json");
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    fs::write(&manifest_path, &manifest_bytes)?;
    Ok(manifest)
}
