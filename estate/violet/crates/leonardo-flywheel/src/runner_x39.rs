//! Pure-Rust Study X-39 Blade GPU evaluation slot runner
//! (`dev-x39-05b-full24-k1`, `dev-x39-15b-full-k1`, `dev-x39-15b-full-k3`, `confirm-x39`)
//! with native `mistralrs-v0.9.5` ISQ (`Q8_0`) serving and in-process Z3 + Varisat deliberation.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use leonardo_lexical::admission::AdmissionStatus;
use leonardo_lexical::b0_lexical::{FrozenDraft, TickTrace};
use leonardo_lexical::flywheel::{format_repair_prompt, gate_check_proposal};
use leonardo_verify::z3_adapter::Z3Adapter;
use serde::Deserialize;
use serde_json::json;

use crate::mistral_srv::MistralServer;
use crate::runner_assets::{
    ConfirmNomination, EngineEntry, ExportedPromptsDoc, FrozenDraftFileOut, REPO_ROOT, X35_RUNS,
};
use crate::sys_metrics::{current_cgroup_dir, sha256_bytes, sha256_file};

pub const X39_RUNS: &str = "/data/violet/x39-runs";

#[derive(Deserialize)]
struct X39CheckpointRef {
    dir: String,
    weights_sha256: String,
    train_receipt_sha256: String,
    #[serde(default)]
    in_situ_quant: Option<String>,
    #[serde(default)]
    uqff_file: Option<String>,
    #[serde(default)]
    uqff_sha256: Option<String>,
}

#[derive(Deserialize)]
struct X39GpuManifest {
    schema: String,
    slots: Vec<String>,
    prompts_sha256: BTreeMap<String, String>,
    colab_checkpoints: BTreeMap<String, X39CheckpointRef>,
    engines: BTreeMap<String, EngineEntry>,
}

struct ResolvedX39Arm {
    model_dir: PathBuf,
    in_situ_quant: Option<String>,
    from_uqff: Option<String>,
    uqff_sha256: Option<String>,
    k_ticks: u32,
    weights_sha256: String,
}

fn resolve_x39_arm(
    arm_id: &str,
    reg: &X39GpuManifest,
    expected_merged_sha: Option<&str>,
) -> Result<ResolvedX39Arm> {
    let (ckpt_key, k_ticks) = match arm_id {
        "x39-05b-full24-k1" | "qwen05b-full24-k1" => ("qwen05b-full24-lora", 1u32),
        "x39-15b-full-k1" | "qwen15b-full-k1" => ("qwen15b-full-lora", 1u32),
        "x39-15b-full-k3" | "qwen15b-full-k3" => ("qwen15b-full-lora", 3u32),
        _ => bail!("unsupported X-39 arm_id: {arm_id}"),
    };
    let ckpt = reg
        .colab_checkpoints
        .get(ckpt_key)
        .with_context(|| format!("missing colab_checkpoints[{ckpt_key}] in experiments/X-39/gpu.json"))?;
    let base_dir = PathBuf::from(&ckpt.dir);
    let w_path = base_dir.join("model.safetensors");
    let tr_path = base_dir.join("train_receipt.json");
    let actual_w_sha = sha256_file(&w_path)?;
    if actual_w_sha != ckpt.weights_sha256 {
        bail!(
            "X-39 checkpoint weights SHA-256 mismatch for {}: actual={actual_w_sha} != reg={}",
            w_path.display(),
            ckpt.weights_sha256
        );
    }
    let actual_tr_sha = sha256_file(&tr_path)?;
    if actual_tr_sha != ckpt.train_receipt_sha256 {
        bail!(
            "X-39 train_receipt.json SHA-256 mismatch for {}: actual={actual_tr_sha} != reg={}",
            tr_path.display(),
            ckpt.train_receipt_sha256
        );
    }
    if let Some(exp) = expected_merged_sha
        && actual_w_sha != exp
    {
        bail!("X-39 merged weights SHA-256 differs from confirm_nomination.json");
    }
    let (model_dir, from_uqff, uqff_sha256) = if let Some(uqff_str) = &ckpt.uqff_file {
        let up = PathBuf::from(uqff_str);
        let exp_usha = ckpt
            .uqff_sha256
            .as_deref()
            .context("uqff_file set without uqff_sha256 in gpu.json")?;
        let act_usha = sha256_file(&up)?;
        if act_usha != exp_usha {
            bail!(
                "X-39 UQFF SHA-256 mismatch for {}: actual={act_usha} != reg={exp_usha}",
                up.display()
            );
        }
        let udir = up.parent().context("uqff_file missing parent dir")?.to_path_buf();
        let ubase = up.file_name().and_then(|s| s.to_str()).context("utf8 uqff filename")?.to_string();
        (udir, Some(ubase), Some(act_usha))
    } else {
        (base_dir, None, None)
    };
    Ok(ResolvedX39Arm {
        model_dir,
        in_situ_quant: ckpt.in_situ_quant.clone(),
        from_uqff,
        uqff_sha256,
        k_ticks,
        weights_sha256: actual_w_sha,
    })
}

pub fn run_x39_slot(slot: &str, out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)?;
    let reg_path = Path::new(REPO_ROOT).join("experiments/X-39/gpu.json");
    let reg: X39GpuManifest = serde_json::from_str(&fs::read_to_string(&reg_path)?)?;
    if reg.schema != "violet-x39-colab-eval-rust-gpu-v1" || !reg.slots.iter().any(|s| s == slot) {
        bail!("unsupported X-39 slot '{slot}' or unexpected experiments/X-39/gpu.json schema");
    }

    let eng = reg
        .engines
        .get("mistralrs-v0.9.5")
        .context("missing mistralrs-v0.9.5 in experiments/X-39/gpu.json")?;
    let engine_bin = Path::new(&eng.binary);
    if sha256_file(engine_bin)? != eng.sha256 {
        bail!("mistralrs engine digest mismatch for {}", engine_bin.display());
    }

    let (split_name, arm_id, expected_merged_sha) = if slot == "confirm-x39" {
        let nom_path = Path::new(X39_RUNS).join("confirm_nomination.json");
        let nom: ConfirmNomination = serde_json::from_str(
            &fs::read_to_string(&nom_path)
                .with_context(|| format!("missing pre-confirm nomination {}", nom_path.display()))?,
        )?;
        ("confirm", nom.nominated_arm, nom.merged_weights_sha256)
    } else {
        let arm = slot
            .strip_prefix("dev-")
            .with_context(|| format!("invalid X-39 dev slot: {slot}"))?;
        ("dev", arm.to_string(), None)
    };

    let prompts_path = Path::new(X35_RUNS).join(format!("prompts_{split_name}.json"));
    let prompts_raw = fs::read(&prompts_path)?;
    let prompts_sha = sha256_bytes(&prompts_raw);
    let expected_sha = reg
        .prompts_sha256
        .get(split_name)
        .context("missing prompts_sha256 entry")?;
    if &prompts_sha != expected_sha {
        bail!("prompts_{split_name}.json sha256 mismatch: {prompts_sha} != {expected_sha}");
    }
    let prompts: ExportedPromptsDoc = serde_json::from_slice(&prompts_raw)?;

    let arm = resolve_x39_arm(&arm_id, &reg, expected_merged_sha.as_deref())?;
    let kv_tokens = if arm.k_ticks > 1 { 3072 } else { 2048 };
    let log_path = out_dir.join(format!("{arm_id}.server.log"));
    let cg_dir = current_cgroup_dir();
    let mut srv = MistralServer::start(
        engine_bin,
        &arm.model_dir,
        None,
        arm.in_situ_quant.as_deref(),
        arm.from_uqff.as_deref(),
        kv_tokens,
        &prompts.cir_json_schema,
        &log_path,
        cg_dir,
    )?;

    let z3 = Z3Adapter::default();
    let mut drafts = Vec::with_capacity(prompts.cases.len());
    let mut ticks_hist: BTreeMap<String, usize> =
        (1..=arm.k_ticks).map(|t| (t.to_string(), 0)).collect();
    let (mut repairs_attempted, mut repairs_admitted) = (0usize, 0usize);

    for case in &prompts.cases {
        let mut messages = vec![
            json!({"role": "system", "content": prompts.system_prompt}),
            json!({"role": "user", "content": case.user_prompt}),
        ];
        let mut tick_traces: Vec<TickTrace> = Vec::new();
        let (mut cum_gen_ms, mut cum_inter_gate_ms) = (0.0f64, 0.0f64);
        let (mut total_ptok, mut total_ctok) = (0u64, 0u64);
        let (mut final_raw, mut final_err, mut last_nonempty) = (String::new(), None, String::new());
        let t_case = Instant::now();

        for tick in 1..=arm.k_ticks {
            let reply = srv.complete_constrained(&messages, &prompts.cir_json_schema);
            cum_gen_ms += reply.latency_ms;
            if let Some(p) = reply.prompt_tokens { total_ptok += p; }
            if let Some(c) = reply.completion_tokens { total_ctok += c; }
            if !reply.raw_output.is_empty() { last_nonempty.clone_from(&reply.raw_output); }

            if arm.k_ticks == 1 {
                final_raw = reply.raw_output;
                final_err = reply.error;
                *ticks_hist.entry("1".into()).or_insert(0) += 1;
                break;
            }

            let (vrep_opt, gate_ms) = if reply.error.is_none() {
                let tg = Instant::now();
                let vr = gate_check_proposal(
                    &case.public, &reply.raw_output, &arm_id, "constrained", reply.latency_ms, &z3,
                );
                (Some(vr), tg.elapsed().as_secs_f64() * 1000.0)
            } else {
                (None, 0.0)
            };

            let admitted = vrep_opt.as_ref().is_some_and(|v| v.admitted);
            let abstained = vrep_opt
                .as_ref()
                .is_some_and(|v| v.status == AdmissionStatus::AbstainedByModel);
            let repair_prompt = vrep_opt
                .as_ref()
                .map(|v| format_repair_prompt(&reply.raw_output, v))
                .unwrap_or_default();

            tick_traces.push(TickTrace {
                tick,
                raw_output: reply.raw_output.clone(),
                latency_ms: (reply.latency_ms * 1000.0).round() / 1000.0,
                gate_latency_ms: (gate_ms * 1000.0).round() / 1000.0,
                prompt_tokens: reply.prompt_tokens,
                completion_tokens: reply.completion_tokens,
                error: reply.error.clone(),
                violation_report: vrep_opt,
            });

            let elapsed_ms = t_case.elapsed().as_secs_f64() * 1000.0;
            if admitted || abstained || tick == arm.k_ticks || elapsed_ms >= 8000.0 {
                if reply.error.is_some() && !last_nonempty.is_empty() {
                    final_raw = last_nonempty;
                    final_err = None;
                } else {
                    final_raw = reply.raw_output;
                    final_err = reply.error;
                }
                *ticks_hist.entry(tick.to_string()).or_insert(0) += 1;
                if tick > 1 && admitted { repairs_admitted += 1; }
                break;
            }

            repairs_attempted += 1;
            cum_inter_gate_ms += gate_ms;
            messages.push(json!({"role": "assistant", "content": reply.raw_output}));
            messages.push(json!({"role": "user", "content": repair_prompt}));
        }

        drafts.push(FrozenDraft {
            cluster_id: case.public.cluster_id.clone(),
            model_id: arm_id.clone(),
            decoding_mode: "constrained".into(),
            raw_output: final_raw,
            latency_ms: ((cum_gen_ms + cum_inter_gate_ms) * 1000.0).round() / 1000.0,
            prompt_tokens: if total_ptok > 0 { Some(total_ptok) } else { None },
            completion_tokens: if total_ctok > 0 { Some(total_ctok) } else { None },
            error: final_err,
            ticks: if arm.k_ticks > 1 { Some(tick_traces) } else { None },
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

    let out_file = out_dir.join(format!("drafts_{arm_id}_constrained_k{}.json", arm.k_ticks));
    let draft_doc = FrozenDraftFileOut {
        schema: "violet-x39-frozen-drafts-v1".into(),
        split: prompts.split,
        model_id: arm_id.clone(),
        decoding_mode: "constrained".into(),
        k_ticks: arm.k_ticks,
        drafts,
    };
    let draft_raw = (serde_json::to_string_pretty(&draft_doc)? + "\n").into_bytes();
    let draft_sha = sha256_bytes(&draft_raw);
    fs::write(&out_file, &draft_raw)?;

    let receipt = json!({
        "schema": "violet-x39-gpu-slot-receipt-v1",
        "slot": slot,
        "split": split_name,
        "prompts_sha256": prompts_sha,
        "run": {
            "arm_id": arm_id,
            "split": split_name,
            "k_ticks": arm.k_ticks,
            "in_situ_quant": arm.in_situ_quant,
            "from_uqff": arm.from_uqff,
            "uqff_sha256": arm.uqff_sha256,
            "weights_sha256": arm.weights_sha256,
            "constrained_style": constrained_style,
            "cold_load_ms": cold_load_ms,
            "peak_vram_bytes": peak_vram_bytes,
            "peak_ram_bytes": peak_ram_bytes,
            "final_vram_bytes": final_vram_bytes,
            "ticks_histogram": ticks_hist,
            "repairs_attempted": repairs_attempted,
            "repairs_admitted": repairs_admitted,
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
