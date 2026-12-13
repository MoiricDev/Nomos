//! Manifest verification and fail-closed confirm gate for Study X-41 Blade GPU slots.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::sys_metrics::{sha256_bytes, sha256_file};

pub const X41_GPU_MANIFEST_PATH: &str = "/home/kmosoti/Projects/labs/violet/experiments/X-41/gpu.json";
pub const X41_CONFIRM_NOMINATION_PATH: &str = "/data/violet/x41-runs/x41_confirm_nomination.json";
pub const BLADE_VRAM_CAP_BYTES: u64 = 3_584 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct X41GpuManifest {
    pub schema: String,
    pub slots: Vec<String>,
    pub deadline_ms: u64,
    pub max_seqs: usize,
    pub prefix_cache_n: usize,
    pub kv_tokens: usize,
    pub engine_bin: String,
    pub engine_sha256: String,
    pub model_id: String,
    pub model_dir: String,
    pub merged_weights_sha256: String,
    pub uqff_file: String,
    pub uqff_sha256: String,
    pub prompts_paths: BTreeMap<String, String>,
    pub prompts_sha256: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct X41ConfirmNomination {
    pub schema: String,
    pub early_stop_cleared: bool,
    pub nominated_selector: String,
    pub merged_weights_sha256: String,
    pub uqff_sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct X41ArmWall {
    pub arm_id: String,
    pub wall_ms: f64,
    pub count: usize,
    pub errors: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct X41SlotReceipt {
    pub schema: String,
    pub slot: String,
    pub model_id: String,
    pub max_seqs: usize,
    pub prefix_cache_n: usize,
    pub kv_tokens: usize,
    pub deadline_ms: u64,
    pub engine_sha256: String,
    pub merged_weights_sha256: String,
    pub uqff_sha256: String,
    pub prompts_sha256: String,
    pub cold_load_ms: f64,
    pub peak_vram_bytes: u64,
    pub peak_ram_bytes: u64,
    pub final_vram_bytes: u64,
    pub vram_cap_bytes: u64,
    pub vram_cap_ok: bool,
    pub zero_retained_vram_ok: bool,
    pub arms: Vec<X41ArmWall>,
}

pub fn load_x41_manifest() -> Result<X41GpuManifest> {
    let raw = fs::read_to_string(X41_GPU_MANIFEST_PATH)
        .with_context(|| format!("reading {X41_GPU_MANIFEST_PATH}"))?;
    let m: X41GpuManifest = serde_json::from_str(&raw)?;
    if m.schema != "violet-x41-menu-gpu-v1" {
        bail!("unexpected X-41 gpu.json schema: {}", m.schema);
    }
    Ok(m)
}

pub fn verify_x41_assets(
    m: &X41GpuManifest,
    slot: &str,
    prompts_key: &str,
) -> Result<(PathBuf, String)> {
    if !m.slots.iter().any(|s| s == slot) {
        bail!("unsupported X-41 slot `{slot}`");
    }
    let eng_sha = sha256_file(Path::new(&m.engine_bin))?;
    if eng_sha != m.engine_sha256 {
        bail!("engine sha256 mismatch: {eng_sha} != {}", m.engine_sha256);
    }
    let weights_path = Path::new(&m.model_dir).join("model.safetensors");
    let w_sha = sha256_file(&weights_path)?;
    if w_sha != m.merged_weights_sha256 {
        bail!("model.safetensors sha256 mismatch: {w_sha} != {}", m.merged_weights_sha256);
    }
    let uqff_sha = sha256_file(Path::new(&m.uqff_file))?;
    if uqff_sha != m.uqff_sha256 {
        bail!("uqff sha256 mismatch: {uqff_sha} != {}", m.uqff_sha256);
    }
    let prompts_path = m
        .prompts_paths
        .get(prompts_key)
        .with_context(|| format!("gpu.json missing prompts_paths entry `{prompts_key}`"))?;
    let expected_psha = m
        .prompts_sha256
        .get(prompts_key)
        .with_context(|| format!("gpu.json missing prompts_sha256 entry `{prompts_key}`"))?;
    let p_bytes = fs::read(prompts_path).with_context(|| format!("reading {prompts_path}"))?;
    let actual_psha = sha256_bytes(&p_bytes);
    if &actual_psha != expected_psha {
        bail!("prompts `{prompts_key}` sha256 mismatch: {actual_psha} != {expected_psha}");
    }
    Ok((PathBuf::from(prompts_path), actual_psha))
}

pub fn verify_x41_confirm_nomination(m: &X41GpuManifest) -> Result<X41ConfirmNomination> {
    let p = Path::new(X41_CONFIRM_NOMINATION_PATH);
    if !p.exists() {
        bail!("fail-closed: x41-confirm requires frozen {X41_CONFIRM_NOMINATION_PATH}");
    }
    let nom: X41ConfirmNomination = serde_json::from_slice(&fs::read(p)?)?;
    if nom.schema != "violet-x41-confirm-nomination-v1" || !nom.early_stop_cleared {
        bail!("fail-closed: invalid or non-cleared x41_confirm_nomination.json");
    }
    if nom.merged_weights_sha256 != m.merged_weights_sha256 || nom.uqff_sha256 != m.uqff_sha256 {
        bail!("fail-closed: confirm nomination weight/UQFF digest mismatch");
    }
    Ok(nom)
}
