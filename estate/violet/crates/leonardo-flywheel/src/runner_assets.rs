//! Manifest structures and arm asset resolution for Study X-37 runner.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::{PublicPromptCase, Split};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sys_metrics::sha256_file;
use crate::train::TrainReceipt;

pub(crate) const REPO_ROOT: &str = "/home/kmosoti/Projects/labs/violet";
pub(crate) const X35_RUNS: &str = "/data/violet/x35-runs";
pub(crate) const X37_RUNS: &str = "/data/violet/x37-runs";

#[derive(Deserialize)]
pub(crate) struct GpuManifest {
    pub schema: String,
    pub slots: Vec<String>,
    pub prompts_sha256: BTreeMap<String, String>,
    pub train_flywheel_sha256: String,
    pub engines: BTreeMap<String, EngineEntry>,
    pub manifests: BTreeMap<String, ModelManifestRef>,
}

#[derive(Deserialize)]
pub(crate) struct EngineEntry {
    pub binary: String,
    pub sha256: String,
}

#[derive(Deserialize)]
pub(crate) struct ModelManifestRef {
    pub path: String,
    pub sha256: String,
}

#[derive(Deserialize)]
pub(crate) struct ExportedPromptsDoc {
    pub split: Split,
    pub system_prompt: String,
    pub cir_json_schema: Value,
    pub cases: Vec<ExportedCaseDoc>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct ExportedCaseDoc {
    #[serde(flatten)]
    pub public: PublicPromptCase,
    pub user_prompt: String,
}

#[derive(Deserialize)]
pub(crate) struct ConfirmNomination {
    pub nominated_arm: String,
    pub merged_weights_sha256: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct FrozenDraftFileOut {
    pub schema: String,
    pub split: Split,
    pub model_id: String,
    pub decoding_mode: String,
    pub k_ticks: u32,
    pub drafts: Vec<FrozenDraft>,
}

pub(crate) struct ResolvedArm {
    pub model_dir: PathBuf,
    pub gguf_file: Option<PathBuf>,
    pub k_ticks: u32,
    pub weights_sha256: String,
}

pub(crate) fn resolve_arm(
    arm_id: &str,
    reg: &GpuManifest,
    expected_merged_sha: Option<&str>,
) -> Result<ResolvedArm> {
    let root = Path::new(REPO_ROOT);
    if arm_id == "qwen15b-k3" {
        let mref = reg
            .manifests
            .get("qwen2.5-coder-1.5b-instruct-q4_k_m")
            .context("missing qwen15b manifest in gpu.json")?;
        let mpath = root.join(&mref.path);
        if sha256_file(&mpath)? != mref.sha256 {
            bail!("manifest digest mismatch for {}", mpath.display());
        }
        let mval: Value = serde_json::from_str(&fs::read_to_string(&mpath)?)?;
        let local_dir = PathBuf::from(mval["local_dir"].as_str().context("local_dir")?);
        let gguf_name = mval["primary_weight"]["file"]
            .as_str()
            .context("primary_weight.file")?;
        let gguf_sha_exp = mval["primary_weight"]["sha256"]
            .as_str()
            .context("primary_weight.sha256")?;
        let gguf_path = local_dir.join(gguf_name);
        let w_sha = sha256_file(&gguf_path)?;
        if w_sha != gguf_sha_exp {
            bail!("GGUF digest mismatch for {}", gguf_path.display());
        }
        return Ok(ResolvedArm {
            model_dir: local_dir,
            gguf_file: Some(gguf_path),
            k_ticks: 3,
            weights_sha256: w_sha,
        });
    }
    if arm_id == "qwen05b-lora-k1" || arm_id == "qwen05b-lora-k3" {
        let k = if arm_id.ends_with("-k1") { 1 } else { 3 };
        let merged_dir = Path::new(X37_RUNS).join("qwen05b-flywheel-lora-merged");
        let wpath = merged_dir.join("model.safetensors");
        let tr_path = merged_dir.join("train_receipt.json");
        let tr: TrainReceipt = serde_json::from_str(
            &fs::read_to_string(&tr_path)
                .with_context(|| format!("missing merged LoRA receipt {}", tr_path.display()))?,
        )?;
        let w_sha = sha256_file(&wpath)?;
        if w_sha != tr.merged_weights_sha256 {
            bail!("merged LoRA weights digest differs from train_receipt.json");
        }
        if let Some(exp) = expected_merged_sha
            && w_sha != exp
        {
            bail!("merged LoRA weights digest differs from confirm_nomination.json");
        }
        return Ok(ResolvedArm {
            model_dir: merged_dir,
            gguf_file: None,
            k_ticks: k,
            weights_sha256: w_sha,
        });
    }
    bail!("unsupported X-37 arm_id: {arm_id}")
}
