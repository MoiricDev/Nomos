//! Manifest-driven `run-eval-ladder` orchestrator (`MistralUqff`, `BarbCandleCli`, `BarbBurnNative`)
//! with pre-confirm nomination lock, `<= 3,072 MiB` / `0 B` VRAM hygiene, and `workflow/report-run`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use leonardo_lexical::x45_study::X45StudyPromptsDoc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::eval_ladder_backends::{BackendRunArtifacts, LadderBackend};
use crate::eval_ladder_mistral::dispatch_ladder_backend;
pub use crate::eval_ladder_report::{FabricReportOutcome, ReportRunConfig};
use crate::eval_ladder_report::{
    epoch_secs_now, git_head_revision, report_terminal_attempt, utc_rfc3339_now,
};
use crate::eval_ladder_score::{X46_EDGE_VRAM_CAP_BYTES, X46ScoreSplit};
use crate::runner_x45::load_x45_confirm_nomination;
use crate::sys_metrics::sha256_bytes;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LadderPromptAsset {
    pub path: String,
    pub sha256: String,
    pub representation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LadderRungSpec {
    pub rung_id: String,
    pub arm_id: String,
    pub prompt_key: String,
    pub backend: LadderBackend,
    #[serde(default)]
    pub vram_cap_bytes: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EvalLadderManifest {
    pub schema: String,
    pub split: X46ScoreSplit,
    #[serde(default)]
    pub requires_nomination: bool,
    #[serde(default)]
    pub nomination_path: Option<String>,
    pub prompts: BTreeMap<String, LadderPromptAsset>,
    pub rungs: Vec<LadderRungSpec>,
    #[serde(default)]
    pub report_run: Option<ReportRunConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EvalLadderReceipt {
    pub schema: String,
    pub split: X46ScoreSplit,
    pub manifest_sha256: String,
    pub nomination_sha256: Option<String>,
    pub rungs_executed: usize,
    pub all_vram_ok: bool,
    pub rung_receipts: Vec<Value>,
    pub fabric_reports: Vec<FabricReportOutcome>,
}

fn split_requires_nomination(split: X46ScoreSplit) -> bool {
    matches!(
        split,
        X46ScoreSplit::Confirm256
            | X46ScoreSplit::LegacyConfirm
            | X46ScoreSplit::Custodian1024
            | X46ScoreSplit::SansioHoldout
            | X46ScoreSplit::SansioBench48
    )
}

fn validate_ladder_prompts(
    asset: &LadderPromptAsset,
    split: X46ScoreSplit,
    key: &str,
) -> Result<(PathBuf, X45StudyPromptsDoc)> {
    let path = PathBuf::from(&asset.path);
    let raw = fs::read(&path).with_context(|| format!("reading prompts `{}`", path.display()))?;
    let sha = sha256_bytes(&raw);
    if sha != asset.sha256 {
        bail!(
            "prompts `{key}` SHA-256 mismatch: {sha} != {}",
            asset.sha256
        );
    }
    let doc: X45StudyPromptsDoc = serde_json::from_slice(&raw).context("parsing prompts doc")?;
    if doc.schema != "violet-x46-study-prompts-v1" && doc.schema != "violet-x45-study-prompts-v1" {
        bail!("unexpected prompts schema `{}` for `{key}`", doc.schema);
    }
    if doc.subset != split.as_str() {
        bail!(
            "subset mismatch for `{key}`: `{}` != `{}`",
            doc.subset,
            split.as_str()
        );
    }
    if doc.cases.is_empty() {
        bail!("prompts `{key}` has 0 cases");
    }
    for c in &doc.cases {
        if !doc.system_prompts.contains_key(&c.domain) {
            bail!("prompts `{key}` missing system_prompts[{}]", c.domain);
        }
        if !split.is_sansio() && !doc.schemas.contains_key(&c.domain) {
            bail!("prompts `{key}` missing schemas[{}]", c.domain);
        }
    }
    Ok((path, doc))
}

pub fn run_eval_ladder(
    manifest_path: &Path,
    out_dir: &Path,
    only_rung: Option<&str>,
    nomination_override: Option<&Path>,
    report_run_flag: bool,
) -> Result<EvalLadderReceipt> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let raw_manifest =
        fs::read(manifest_path).with_context(|| format!("reading {}", manifest_path.display()))?;
    let manifest_sha256 = sha256_bytes(&raw_manifest);
    let manifest: EvalLadderManifest =
        serde_json::from_slice(&raw_manifest).context("parsing EvalLadderManifest")?;
    if manifest.schema != "violet-x46-eval-ladder-manifest-v1"
        && manifest.schema != "violet-x47-eval-ladder-manifest-v1"
    {
        bail!("unexpected manifest schema `{}`", manifest.schema);
    }

    let needs_nom = manifest.requires_nomination || split_requires_nomination(manifest.split);
    let nom_sha = if needs_nom {
        let nom_p = nomination_override
            .map(PathBuf::from)
            .or_else(|| manifest.nomination_path.as_deref().map(PathBuf::from))
            .unwrap_or_else(|| out_dir.join("x46_confirm_nomination.json"));
        let (_, sha) = load_x45_confirm_nomination(&nom_p)?;
        Some(sha)
    } else {
        None
    };

    let rep_cfg = {
        let mut c = manifest.report_run.clone().unwrap_or_default();
        if report_run_flag {
            c.enabled = true;
        }
        c
    };
    let inv_tag = rep_cfg
        .run_tag
        .clone()
        .unwrap_or_else(|| format!("{}-{}", &manifest_sha256[..6], epoch_secs_now()));
    let (mut rung_receipts, mut fabric_reports, mut all_vram_ok) = (Vec::new(), Vec::new(), true);

    for rung in &manifest.rungs {
        if let Some(only) = only_rung
            && rung.rung_id != only
        {
            continue;
        }
        let asset = manifest
            .prompts
            .get(&rung.prompt_key)
            .with_context(|| format!("manifest missing prompts[{}]", rung.prompt_key))?;
        let (prompt_path, doc) = validate_ladder_prompts(asset, manifest.split, &rung.prompt_key)?;
        let rung_dir = out_dir.join(format!("rung_{}", rung.rung_id));
        fs::create_dir_all(&rung_dir)?;
        let free_form = manifest.split.is_sansio();
        let art: BackendRunArtifacts =
            dispatch_ladder_backend(rung, free_form, &doc, &prompt_path, &rung_dir)?;

        let vram_cap = rung.vram_cap_bytes.unwrap_or(X46_EDGE_VRAM_CAP_BYTES);
        let vram_ok = art.peak_vram_bytes <= vram_cap && art.final_vram_bytes == 0;
        all_vram_ok &= vram_ok;
        let status_str = if vram_ok && art.errors == 0 {
            "passed"
        } else {
            "failed"
        };
        let rcpt = json!({
            "schema": "violet-x46-ladder-rung-receipt-v1",
            "status": status_str,
            "service_exit": if vram_ok { 0 } else { 1 },
            "finished_at": utc_rfc3339_now(),
            "source_revision": git_head_revision(),
            "split": manifest.split.as_str(),
            "rung_id": rung.rung_id,
            "arm_id": rung.arm_id,
            "representation": asset.representation,
            "prompts_sha256": asset.sha256,
            "peak_vram_bytes": art.peak_vram_bytes,
            "peak_ram_bytes": art.peak_ram_bytes,
            "final_vram_bytes": art.final_vram_bytes,
            "vram_cap_bytes": vram_cap,
            "vram_cap_ok": vram_ok,
            "bf16_evicted_to_drive": art.bf16_evicted_to_drive,
            "evicted_receipt_sha256": art.evicted_receipt_sha256,
            "runs": {
                rung.prompt_key.as_str(): {
                    "path": art.drafts_path.display().to_string(),
                    "sha256": art.drafts_sha256,
                    "count": art.count,
                    "errors": art.errors,
                    "mean_latency_ms": art.mean_latency_ms,
                }
            }
        });
        let rcpt_path = rung_dir.join("receipt.json");
        fs::write(&rcpt_path, serde_json::to_string_pretty(&rcpt)? + "\n")?;
        if rep_cfg.enabled {
            let run_id = format!("x46-{}-{}-{inv_tag}", manifest.split.as_str(), rung.rung_id);
            fabric_reports.push(report_terminal_attempt(
                &rep_cfg,
                &rcpt_path,
                &run_id,
                &rung.arm_id,
                &asset.sha256,
                &art.drafts_sha256,
            )?);
        }
        rung_receipts.push(rcpt);
    }

    let summary = EvalLadderReceipt {
        schema: "violet-x46-ladder-receipt-v1".into(),
        split: manifest.split,
        manifest_sha256,
        nomination_sha256: nom_sha,
        rungs_executed: rung_receipts.len(),
        all_vram_ok,
        rung_receipts,
        fabric_reports,
    };
    fs::write(
        out_dir.join("eval_ladder_receipt.json"),
        serde_json::to_string_pretty(&summary)? + "\n",
    )?;
    if !all_vram_ok {
        bail!("X-46 eval ladder VRAM hygiene failure");
    }
    Ok(summary)
}
