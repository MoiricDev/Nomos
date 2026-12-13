//! Execution backend descriptors (`MistralUqff`, `BarbCandleCli`, `BarbBurnNative`)
//! plus `MistralUqff` runner and shared draft artifact writer for `eval_ladder`.
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::x45_study::X45StudyPromptsDoc;
use serde::{Deserialize, Serialize};

use crate::archive_receipt::verify_bf16_checkpoint_dir;
use crate::mistral_srv::MistralServer;
use crate::runner_assets::FrozenDraftFileOut;
use crate::sys_metrics::{current_cgroup_dir, sha256_bytes, sha256_file};
use crate::x41_srv::{GenParams, chat_messages, complete_custom};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LadderBackend {
    MistralUqff {
        engine_bin: String,
        engine_sha256: String,
        uqff_file: String,
        uqff_sha256: String,
        #[serde(default)]
        bf16_ckpt_dir: Option<String>,
        #[serde(default)]
        weights_sha256: Option<String>,
        #[serde(default)]
        train_receipt_sha256: Option<String>,
        #[serde(default = "default_kv_tokens")]
        kv_tokens: usize,
        #[serde(default = "default_prefix_cache")]
        prefix_cache_n: usize,
        #[serde(default = "default_max_seqs")]
        max_seqs: usize,
    },
    BarbCandleCli {
        binary: String,
        #[serde(default)]
        binary_sha256: Option<String>,
        candle_rung: String,
        model_path: String,
        #[serde(default)]
        model_sha256: Option<String>,
        tokenizer_path: String,
        #[serde(default)]
        config_path: Option<String>,
        #[serde(default = "default_candle_max_tokens")]
        max_tokens: usize,
        #[serde(default)]
        tool_context: Option<String>,
        #[serde(default)]
        batch_mode: bool,
    },
    BarbBurnNative {
        binary: String,
        #[serde(default)]
        binary_sha256: Option<String>,
        #[serde(default = "default_burn_backend")]
        backend_mode: String,
        #[serde(default = "default_accelerator")]
        accelerator: String,
        #[serde(default)]
        slab_path: Option<String>,
        #[serde(default)]
        slab_sha256: Option<String>,
        #[serde(default)]
        deliberation_steps: Option<usize>,
        #[serde(default)]
        use_metron_stdio: bool,
        #[serde(default)]
        prefix_mode: Option<String>,
        #[serde(default)]
        modernbert_dir: Option<String>,
        #[serde(default)]
        qwen_dir: Option<String>,
        #[serde(default)]
        checkpoint: Option<String>,
        #[serde(default)]
        freeform_max_tokens: Option<usize>,
        #[serde(default)]
        extra_args: Vec<String>,
    },
    B0Lexical {},
    MistralSafetensors {
        engine_bin: String,
        #[serde(default)]
        engine_sha256: Option<String>,
        model_dir: String,
        #[serde(default)]
        weights_sha256: Option<String>,
        #[serde(default = "default_kv_tokens")]
        kv_tokens: usize,
        #[serde(default = "default_prefix_cache")]
        prefix_cache_n: usize,
        #[serde(default = "default_max_seqs")]
        max_seqs: usize,
        #[serde(default)]
        max_tokens: Option<usize>,
        #[serde(default)]
        few_shot_train_examples: bool,
    },
    OpenDcoderDiffusion {
        model_dir: String,
        #[serde(default)]
        weights_sha256: Option<String>,
        #[serde(default)]
        max_new_tokens: Option<usize>,
        #[serde(default)]
        steps: Option<usize>,
        #[serde(default)]
        few_shot_train_examples: bool,
    },
}

fn default_kv_tokens() -> usize {
    1536
}
fn default_prefix_cache() -> usize {
    16
}
fn default_max_seqs() -> usize {
    1
}
fn default_candle_max_tokens() -> usize {
    180
}
fn default_burn_backend() -> String {
    "auto".into()
}
fn default_accelerator() -> String {
    "blade".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackendRunArtifacts {
    pub drafts_path: PathBuf,
    pub drafts_sha256: String,
    pub count: usize,
    pub errors: usize,
    pub mean_latency_ms: f64,
    pub peak_vram_bytes: u64,
    pub peak_ram_bytes: u64,
    pub final_vram_bytes: u64,
    pub bf16_evicted_to_drive: bool,
    pub evicted_receipt_sha256: Option<String>,
}

pub(crate) fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub(crate) fn verify_opt_sha(path: &Path, expected: Option<&str>, label: &str) -> Result<String> {
    let actual = sha256_file(path)?;
    if let Some(exp) = expected
        && actual != exp
    {
        bail!(
            "{label} SHA-256 mismatch for {}: {actual} != {exp}",
            path.display()
        );
    }
    Ok(actual)
}

#[allow(clippy::too_many_arguments)]
pub fn run_mistral_uqff(
    arm_id: &str,
    free_form: bool,
    doc: &X45StudyPromptsDoc,
    out_dir: &Path,
    suffix: &str,
    engine_bin: &str,
    engine_sha256: &str,
    uqff_file: &str,
    uqff_sha256: &str,
    bf16_ckpt_dir: Option<&str>,
    weights_sha256: Option<&str>,
    train_receipt_sha256: Option<&str>,
    kv_tokens: usize,
    prefix_cache_n: usize,
    max_seqs: usize,
) -> Result<BackendRunArtifacts> {
    let (mut bf16_evicted, mut evicted_sha) = (false, None);
    if let (Some(dir), Some(w_sha), Some(tr_sha)) =
        (bf16_ckpt_dir, weights_sha256, train_receipt_sha256)
    {
        let ver = verify_bf16_checkpoint_dir(Path::new(dir), w_sha, tr_sha, arm_id)?;
        bf16_evicted = ver.evicted_to_drive;
        evicted_sha = ver.archive_receipt_sha256;
    }
    let uqff_path = PathBuf::from(uqff_file);
    let _ = verify_opt_sha(&uqff_path, Some(uqff_sha256), "uqff")?;
    let engine_p = Path::new(engine_bin);
    let _ = verify_opt_sha(engine_p, Some(engine_sha256), "mistralrs")?;

    let uqff_dir = uqff_path.parent().context("uqff_file missing parent dir")?;
    let uqff_name = uqff_path
        .file_name()
        .and_then(|s| s.to_str())
        .context("utf8 uqff name")?;
    let log_path = out_dir.join(format!("{arm_id}.server.log"));
    let mut srv = match MistralServer::start_configured(
        engine_p,
        uqff_dir,
        None,
        None,
        Some(uqff_name),
        kv_tokens,
        &doc.cir_json_schema,
        &log_path,
        current_cgroup_dir(),
        max_seqs,
        prefix_cache_n,
    ) {
        Ok(s) => s,
        Err(_) => MistralServer::start_configured(
            engine_p,
            uqff_dir,
            None,
            None,
            Some(uqff_name),
            kv_tokens,
            &doc.cir_json_schema,
            &log_path,
            current_cgroup_dir(),
            max_seqs,
            0,
        )?,
    };

    let mode = if free_form { "free" } else { "constrained" };
    let mut drafts = Vec::with_capacity(doc.cases.len());
    for case in &doc.cases {
        let params = if free_form {
            GenParams {
                temperature: 0.0,
                top_p: None,
                seed: 42,
                max_tokens: 384,
                schema: None,
                timeout_secs: 45,
            }
        } else {
            GenParams {
                temperature: 0.0,
                top_p: None,
                seed: 42,
                max_tokens: 220,
                schema: Some(("x46_proposal", &doc.schemas[&case.domain])),
                timeout_secs: 45,
            }
        };
        let msgs = chat_messages(&doc.system_prompts[&case.domain], &case.user_prompt);
        let r = complete_custom(&mut srv, &msgs, &params);
        drafts.push(FrozenDraft {
            cluster_id: case.cluster_id.clone(),
            model_id: arm_id.into(),
            decoding_mode: mode.into(),
            raw_output: r.raw_output,
            latency_ms: round3(r.latency_ms),
            prompt_tokens: r.prompt_tokens,
            completion_tokens: r.completion_tokens,
            error: r.error,
            ticks: None,
        });
    }
    let (peak_vram, peak_ram) = (srv.peak_vram_bytes, srv.peak_ram_bytes);
    let final_vram = srv.shutdown();
    write_drafts_artifact(
        out_dir,
        arm_id,
        suffix,
        doc,
        mode,
        drafts,
        peak_vram,
        peak_ram,
        final_vram,
        bf16_evicted,
        evicted_sha,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_drafts_artifact(
    out_dir: &Path,
    arm_id: &str,
    suffix: &str,
    doc: &X45StudyPromptsDoc,
    mode: &str,
    drafts: Vec<FrozenDraft>,
    peak_vram_bytes: u64,
    peak_ram_bytes: u64,
    final_vram_bytes: u64,
    bf16_evicted_to_drive: bool,
    evicted_receipt_sha256: Option<String>,
) -> Result<BackendRunArtifacts> {
    let count = drafts.len();
    let errors = drafts.iter().filter(|d| d.error.is_some()).count();
    let mean_latency_ms =
        round3(drafts.iter().map(|d| d.latency_ms).sum::<f64>() / (count.max(1) as f64));
    let out_file = out_dir.join(format!("drafts_{arm_id}_{suffix}.json"));
    let out_doc = FrozenDraftFileOut {
        schema: "violet-x46-ladder-frozen-drafts-v1".into(),
        split: doc.split,
        model_id: arm_id.into(),
        decoding_mode: mode.into(),
        k_ticks: 1,
        drafts,
    };
    let raw = (serde_json::to_string_pretty(&out_doc)? + "\n").into_bytes();
    let drafts_sha256 = sha256_bytes(&raw);
    fs::write(&out_file, &raw)?;
    Ok(BackendRunArtifacts {
        drafts_path: out_file,
        drafts_sha256,
        count,
        errors,
        mean_latency_ms,
        peak_vram_bytes,
        peak_ram_bytes,
        final_vram_bytes,
        bf16_evicted_to_drive,
        evicted_receipt_sha256,
    })
}
