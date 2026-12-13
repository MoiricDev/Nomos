//! Pure-Rust Study X-43 Blade GPU evaluation slot runner (`x43-<split>-<arm>`)
//! serving CPU-quantized `Q8_0` UQFF `1.5B` checkpoints inside `fedora-blade`'s `3,584 MiB` cap
//! (`device_layers=["0:28"]`, `dtype="f32"`, `paged_attn="off"`, `K=1` greedy constrained decoding).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use leonardo_lexical::b0_lexical::FrozenDraft;
use serde::Deserialize;
use serde_json::json;

use crate::mistral_srv::MistralServer;
use crate::runner_assets::{EngineEntry, ExportedPromptsDoc, FrozenDraftFileOut, REPO_ROOT};
use crate::sys_metrics::{current_cgroup_dir, sha256_bytes, sha256_file};

pub const X43_RUNS: &str = "/data/violet/x43-runs";

#[derive(Deserialize)]
struct X43CheckpointRef {
    dir: String,
    weights_sha256: String,
    train_receipt_sha256: String,
    uqff_file: String,
    uqff_sha256: String,
}

#[derive(Deserialize)]
struct X43GpuManifest {
    schema: String,
    slots: Vec<String>,
    prompts_paths: BTreeMap<String, String>,
    prompts_sha256: BTreeMap<String, String>,
    colab_checkpoints: BTreeMap<String, X43CheckpointRef>,
    engines: BTreeMap<String, EngineEntry>,
}

#[derive(Deserialize)]
struct X43ConfirmNomination {
    schema: String,
    approved_confirm_arms: BTreeMap<String, String>,
}

fn parse_x43_slot(slot: &str) -> Result<(&str, &str)> {
    let rest = slot
        .strip_prefix("x43-")
        .with_context(|| format!("invalid X-43 slot `{slot}`"))?;
    for prefix in ["x41-confirm-", "x41-dev-", "legacy-confirm-", "legacy-dev-"] {
        if let Some(arm) = rest.strip_prefix(prefix) {
            let split_key = match prefix {
                "x41-confirm-" => "x41_confirm",
                "x41-dev-" => "x41_dev",
                "legacy-confirm-" => "legacy_confirm",
                "legacy-dev-" => "legacy_dev",
                _ => unreachable!(),
            };
            return Ok((split_key, arm));
        }
    }
    bail!("unrecognized X-43 slot pattern `{slot}`");
}

pub fn run_x43_slot(slot: &str, out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)?;
    let reg_path = Path::new(REPO_ROOT).join("experiments/X-43/gpu.json");
    let reg: X43GpuManifest = serde_json::from_str(&fs::read_to_string(&reg_path)?)?;
    if reg.schema != "violet-x43-colab-eval-rust-gpu-v1" || !reg.slots.iter().any(|s| s == slot) {
        bail!("unsupported X-43 slot `{slot}` or unexpected experiments/X-43/gpu.json schema");
    }

    let (split_key, arm_id) = parse_x43_slot(slot)?;
    let is_confirm = split_key == "x41_confirm" || split_key == "legacy_confirm";

    let ckpt = reg
        .colab_checkpoints
        .get(arm_id)
        .with_context(|| format!("missing colab_checkpoints[{arm_id}] in experiments/X-43/gpu.json"))?;

    let weights_path = PathBuf::from(&ckpt.dir).join("model.safetensors");
    let actual_w_sha = sha256_file(&weights_path)?;
    if actual_w_sha != ckpt.weights_sha256 {
        bail!("X-43 weights SHA-256 mismatch for {arm_id}: {actual_w_sha} != {}", ckpt.weights_sha256);
    }
    let tr_path = PathBuf::from(&ckpt.dir).join("train_receipt.json");
    let actual_tr_sha = sha256_file(&tr_path)?;
    if actual_tr_sha != ckpt.train_receipt_sha256 {
        bail!("X-43 train_receipt SHA-256 mismatch for {arm_id}");
    }
    let uqff_path = PathBuf::from(&ckpt.uqff_file);
    let actual_u_sha = sha256_file(&uqff_path)?;
    if actual_u_sha != ckpt.uqff_sha256 {
        bail!("X-43 UQFF SHA-256 mismatch for {arm_id}: {actual_u_sha} != {}", ckpt.uqff_sha256);
    }

    if is_confirm {
        let nom_path = Path::new(X43_RUNS).join("x43_confirm_nomination.json");
        let nom: X43ConfirmNomination = serde_json::from_str(
            &fs::read_to_string(&nom_path)
                .with_context(|| format!("missing frozen pre-confirm nomination {}", nom_path.display()))?,
        )?;
        if nom.schema != "violet-x43-confirm-nomination-v1" {
            bail!("unexpected nomination schema `{}`", nom.schema);
        }
        let exp_w = nom
            .approved_confirm_arms
            .get(arm_id)
            .with_context(|| format!("arm `{arm_id}` not listed in x43_confirm_nomination.json"))?;
        if exp_w != &actual_w_sha {
            bail!("arm `{arm_id}` weights SHA-256 differs from x43_confirm_nomination.json");
        }
    }

    let eng = reg
        .engines
        .get("mistralrs-v0.9.5")
        .context("missing mistralrs-v0.9.5 in experiments/X-43/gpu.json")?;
    let engine_bin = Path::new(&eng.binary);
    if sha256_file(engine_bin)? != eng.sha256 {
        bail!("mistralrs engine digest mismatch for {}", engine_bin.display());
    }

    let prompts_path = PathBuf::from(
        reg.prompts_paths
            .get(split_key)
            .with_context(|| format!("missing prompts_paths[{split_key}]"))?,
    );
    let prompts_raw = fs::read(&prompts_path)?;
    let prompts_sha = sha256_bytes(&prompts_raw);
    let expected_psha = reg
        .prompts_sha256
        .get(split_key)
        .with_context(|| format!("missing prompts_sha256[{split_key}]"))?;
    if &prompts_sha != expected_psha {
        bail!("prompts `{split_key}` SHA-256 mismatch: {prompts_sha} != {expected_psha}");
    }
    let prompts: ExportedPromptsDoc = serde_json::from_slice(&prompts_raw)?;

    let uqff_dir = uqff_path.parent().context("uqff_file missing parent dir")?;
    let uqff_name = uqff_path
        .file_name()
        .and_then(|s| s.to_str())
        .context("utf8 uqff filename")?;
    let log_path = out_dir.join(format!("{arm_id}.server.log"));
    let cg_dir = current_cgroup_dir();
    let mut srv = MistralServer::start(
        engine_bin,
        uqff_dir,
        None,
        None,
        Some(uqff_name),
        2048,
        &prompts.cir_json_schema,
        &log_path,
        cg_dir,
    )?;

    let mut drafts = Vec::with_capacity(prompts.cases.len());
    for case in &prompts.cases {
        let messages = vec![
            json!({"role": "system", "content": prompts.system_prompt}),
            json!({"role": "user", "content": case.user_prompt}),
        ];
        let reply = srv.complete_constrained(&messages, &prompts.cir_json_schema);
        drafts.push(FrozenDraft {
            cluster_id: case.public.cluster_id.clone(),
            model_id: arm_id.to_string(),
            decoding_mode: "constrained".into(),
            raw_output: reply.raw_output,
            latency_ms: (reply.latency_ms * 1000.0).round() / 1000.0,
            prompt_tokens: reply.prompt_tokens,
            completion_tokens: reply.completion_tokens,
            error: reply.error,
            ticks: None,
        });
    }

    let cold_load_ms = srv.cold_load_ms;
    let peak_vram_bytes = srv.peak_vram_bytes;
    let peak_ram_bytes = srv.peak_ram_bytes;
    let constrained_style = srv.constrained_style.clone();
    let final_vram_bytes = srv.shutdown();

    let count = drafts.len();
    let errors = drafts.iter().filter(|d| d.error.is_some()).count();
    let mean_lat = drafts.iter().map(|d| d.latency_ms).sum::<f64>() / (count.max(1) as f64);

    let out_file = out_dir.join(format!("drafts_{arm_id}_constrained_k1.json"));
    let draft_doc = FrozenDraftFileOut {
        schema: "violet-x43-frozen-drafts-v1".into(),
        split: prompts.split,
        model_id: arm_id.to_string(),
        decoding_mode: "constrained".into(),
        k_ticks: 1,
        drafts,
    };
    let draft_raw = (serde_json::to_string_pretty(&draft_doc)? + "\n").into_bytes();
    let draft_sha = sha256_bytes(&draft_raw);
    fs::write(&out_file, &draft_raw)?;

    let receipt = json!({
        "schema": "violet-x43-gpu-slot-receipt-v1",
        "slot": slot,
        "split": split_key,
        "prompts_sha256": prompts_sha,
        "run": {
            "arm_id": arm_id,
            "split": split_key,
            "k_ticks": 1,
            "from_uqff": uqff_name,
            "uqff_sha256": actual_u_sha,
            "weights_sha256": actual_w_sha,
            "constrained_style": constrained_style,
            "cold_load_ms": cold_load_ms,
            "peak_vram_bytes": peak_vram_bytes,
            "peak_ram_bytes": peak_ram_bytes,
            "final_vram_bytes": final_vram_bytes,
            "drafts_path": out_file.display().to_string(),
            "drafts_sha256": draft_sha,
            "count": count,
            "errors": errors,
            "mean_latency_ms": (mean_lat * 1000.0).round() / 1000.0,
        }
    });
    let rcpt_raw = serde_json::to_string_pretty(&receipt)? + "\n";
    fs::write(out_dir.join("receipt.json"), &rcpt_raw)?;
    println!("{rcpt_raw}");
    Ok(())
}
