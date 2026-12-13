//! Pure-Rust Candle bidirectional masked diffusion runner (`B6`: `fredzzp/open-dcoder-0.5B`)
//! implementing `generation_utils.py` (`is_causal=False`, right-shifted logits, `alg="entropy"`).
#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use candle_core::{D, DType, Device, Tensor};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::x44_study::StudyDomain;
use leonardo_lexical::x44_study::frames::extract_balanced_json;
use leonardo_lexical::x45_study::X45StudyPromptsDoc;
use serde_json::Value;
use tokenizers::Tokenizer;

use crate::eval_ladder_backends::{
    BackendRunArtifacts, round3, verify_opt_sha, write_drafts_artifact,
};
use crate::qwen2::{LoraLoadSpec, Qwen2Config, Qwen2Model};
use crate::sys_metrics::{
    Rng64, current_cgroup_dir, sample_dmem_bytes, sample_proc_rss_bytes, wait_vram_zero,
};
use crate::x47_few_shot::few_shot_h46a_block;

pub const EXPECTED_DCODER_MASK_TOKEN_ID: u32 = 151_643;
pub const DCODER_IM_END_TOKEN_ID: u32 = 151_645;
pub const DCODER_M_TOKEN_ID: u32 = 151_665;
pub const DEFAULT_DCODER_STEPS: usize = 16;
pub const DEFAULT_DCODER_EPS: f64 = 1e-3;

fn select_dcoder_device() -> Result<(Device, DType)> {
    #[cfg(feature = "cuda")]
    return Ok((Device::new_cuda(0).context("CUDA device 0")?, DType::BF16));
    #[cfg(not(feature = "cuda"))]
    Ok((Device::Cpu, DType::F32))
}

fn read_verified_mask_token_id(model_dir: &Path) -> Result<u32> {
    let raw = fs::read_to_string(model_dir.join("generation_config.json"))
        .context("reading generation_config.json")?;
    let val: Value = serde_json::from_str(&raw).context("parsing generation_config.json")?;
    let mask_id = val
        .get("mask_token_id")
        .and_then(Value::as_u64)
        .context("generation_config.json missing mask_token_id")?;
    if mask_id != u64::from(EXPECTED_DCODER_MASK_TOKEN_ID) {
        bail!("Open-dCoder mask_token_id mismatch: {mask_id} != {EXPECTED_DCODER_MASK_TOKEN_ID}");
    }
    Ok(mask_id as u32)
}

pub fn format_dcoder_prompt(
    sys_prompt: &str,
    user_prompt: &str,
    domain: &str,
    repr: &str,
    free_form: bool,
    few_shot: bool,
) -> String {
    let mut user = String::new();
    if few_shot
        && !free_form
        && repr == "h46a"
        && let Some(dom) = StudyDomain::from_frame_id(domain)
    {
        user.push_str(&few_shot_h46a_block(dom));
        user.push_str("\n\n");
    }
    user.push_str(user_prompt);
    format!("{sys_prompt}\n\n{user}\n")
}

/// Shift `[seq, vocab]` logits right by 1 (`pos 0 -> logits[0]`, `pos k -> logits[k - 1]`).
pub fn right_shift_logits_2d(logits_2d: &Tensor) -> Result<Tensor> {
    let seq = logits_2d.dim(0)?;
    if seq <= 1 {
        return Ok(logits_2d.clone());
    }
    let head = logits_2d.narrow(0, 0, 1)?;
    let tail = logits_2d.narrow(0, 0, seq - 1)?;
    Ok(Tensor::cat(&[&head, &tail], 0)?)
}

pub fn compute_num_to_unmask(
    num_masked: usize,
    step_idx: usize,
    steps: usize,
    t: f64,
    s: f64,
    eps: f64,
) -> usize {
    if num_masked == 0 {
        return 0;
    }
    if step_idx + 1 >= steps || (s - eps).abs() <= 1e-12 || t <= eps {
        return num_masked;
    }
    let gamma = (1.0 - s / t).clamp(0.0, 1.0);
    ((num_masked as f64) * gamma).floor() as usize
}

pub fn trim_special_padding(gen_ids: &[u32], mask_token_id: u32) -> &[u32] {
    let is_pad =
        |id: u32| id == mask_token_id || id == DCODER_IM_END_TOKEN_ID || id == DCODER_M_TOKEN_ID;
    let start = gen_ids
        .iter()
        .position(|&id| !is_pad(id))
        .unwrap_or(gen_ids.len());
    let rest = &gen_ids[start..];
    let end = rest.iter().position(|&id| is_pad(id)).unwrap_or(rest.len());
    &rest[..end]
}

pub fn extract_dcoder_json_or_trimmed(decoded: &str, free_form: bool) -> String {
    let trimmed = decoded.trim();
    if free_form {
        return trimmed.to_string();
    }
    extract_balanced_json(trimmed)
        .map(str::to_string)
        .unwrap_or_else(|| trimmed.to_string())
}

fn denoise_sequence(
    model: &Qwen2Model,
    prompt_ids: &[u32],
    gen_len: usize,
    mask_token_id: u32,
    steps: usize,
) -> Result<Vec<u32>> {
    if prompt_ids.is_empty() {
        bail!("Open-dCoder prompt encoded to 0 tokens");
    }
    if gen_len == 0 {
        return Ok(Vec::new());
    }
    let prompt_len = prompt_ids.len();
    let mut ids = Vec::with_capacity(prompt_len + gen_len);
    ids.extend_from_slice(prompt_ids);
    ids.resize(prompt_len + gen_len, mask_token_id);

    let mut masked = vec![true; gen_len];
    let mut num_masked = gen_len;
    for i in 0..steps {
        if num_masked == 0 {
            break;
        }
        let hidden = model.forward_hidden_mode(&ids, false)?;
        let h_shift = hidden
            .narrow(1, prompt_len - 1, gen_len)?
            .reshape((gen_len, model.cfg.hidden_size))?;
        let logits = model.lm_head_logits(&h_shift)?;
        let probs = candle_nn::ops::softmax_last_dim(&logits)?;
        let pred_ids: Vec<u32> = logits.argmax(D::Minus1)?.to_vec1()?;
        let log_p = probs.clamp(1e-10f32, 1.0f32)?.log()?;
        let confs: Vec<f32> = (probs * log_p)?.sum(D::Minus1)?.to_vec1()?;

        let t = 1.0 - (1.0 - DEFAULT_DCODER_EPS) * (i as f64) / (steps as f64);
        let s = 1.0 - (1.0 - DEFAULT_DCODER_EPS) * ((i + 1) as f64) / (steps as f64);
        let k = compute_num_to_unmask(num_masked, i, steps, t, s, DEFAULT_DCODER_EPS);
        if k == 0 {
            continue;
        }
        let mut cands: Vec<(usize, f32)> = masked
            .iter()
            .enumerate()
            .filter_map(|(g, &m)| m.then_some((g, confs[g])))
            .collect();
        cands.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (g, _) in cands.into_iter().take(k) {
            ids[prompt_len + g] = pred_ids[g];
            masked[g] = false;
            num_masked -= 1;
        }
    }
    Ok(ids[prompt_len..].to_vec())
}

#[allow(clippy::too_many_arguments)]
pub fn run_opendcoder_diffusion(
    arm_id: &str,
    free_form: bool,
    doc: &X45StudyPromptsDoc,
    out_dir: &Path,
    suffix: &str,
    model_dir: &str,
    weights_sha256: Option<&str>,
    max_new_tokens: Option<usize>,
    steps: Option<usize>,
    few_shot_train_examples: bool,
) -> Result<BackendRunArtifacts> {
    let dir_p = Path::new(model_dir);
    let _ = verify_opt_sha(
        &dir_p.join("model.safetensors"),
        weights_sha256,
        "opendcoder",
    )?;
    let mask_id = read_verified_mask_token_id(dir_p)?;
    let cfg: Qwen2Config = serde_json::from_str(
        &fs::read_to_string(dir_p.join("config.json")).context("reading config.json")?,
    )?;
    let tok = Tokenizer::from_file(dir_p.join("tokenizer.json"))
        .map_err(|e| anyhow::anyhow!("loading tokenizer.json: {e}"))?;

    let gen_len = max_new_tokens.unwrap_or(if free_form { 384 } else { 64 });
    let n_steps = steps.unwrap_or(DEFAULT_DCODER_STEPS).max(1);
    let mode = if free_form { "free" } else { "diffusion" };

    let mut encoded = Vec::with_capacity(doc.cases.len());
    let mut max_p = 0usize;
    for c in &doc.cases {
        let p = format_dcoder_prompt(
            &doc.system_prompts[&c.domain],
            &c.user_prompt,
            &c.domain,
            &doc.representation,
            free_form,
            few_shot_train_examples,
        );
        let ids = tok
            .encode(p.as_str(), true)
            .map_err(|e| anyhow::anyhow!("encoding {}: {e}", c.cluster_id))?
            .get_ids()
            .to_vec();
        max_p = max_p.max(ids.len());
        encoded.push((c.cluster_id.as_str(), ids));
    }

    let cg = current_cgroup_dir();
    let mut peak_vram = sample_dmem_bytes(cg.as_deref());
    let mut peak_ram = sample_proc_rss_bytes(std::process::id());
    let drafts = {
        let (device, dtype) = select_dcoder_device()?;
        let spec = LoraLoadSpec {
            lora_start_layer: cfg.num_hidden_layers,
            lora_r: 0,
            lora_alpha: 1.0,
            max_seq: (max_p + gen_len + 16).max(512),
            dtype,
        };
        let model = Qwen2Model::load_safetensors(dir_p, spec, &device, &mut Rng64::new(42))?;
        device.synchronize()?;
        peak_vram = peak_vram.max(sample_dmem_bytes(cg.as_deref()));
        peak_ram = peak_ram.max(sample_proc_rss_bytes(std::process::id()));

        let mut out = Vec::with_capacity(encoded.len());
        for (cid, p_ids) in &encoded {
            let t0 = Instant::now();
            let gen_ids = denoise_sequence(&model, p_ids, gen_len, mask_id, n_steps)?;
            device.synchronize()?;
            let lat_ms = t0.elapsed().as_secs_f64() * 1000.0;
            peak_vram = peak_vram.max(sample_dmem_bytes(cg.as_deref()));
            peak_ram = peak_ram.max(sample_proc_rss_bytes(std::process::id()));

            let trimmed = trim_special_padding(&gen_ids, mask_id);
            let dec = tok
                .decode(trimmed, true)
                .map_err(|e| anyhow::anyhow!("decoding {cid}: {e}"))?;
            out.push(FrozenDraft {
                cluster_id: (*cid).to_string(),
                model_id: arm_id.into(),
                decoding_mode: mode.into(),
                raw_output: extract_dcoder_json_or_trimmed(&dec, free_form),
                latency_ms: round3(lat_ms),
                prompt_tokens: Some(p_ids.len() as u64),
                completion_tokens: Some(trimmed.len() as u64),
                error: None,
                ticks: None,
            });
        }
        out
    };
    let final_vram = wait_vram_zero(cg.as_deref(), Duration::from_secs(4));
    write_drafts_artifact(
        out_dir, arm_id, suffix, doc, mode, drafts, peak_vram, peak_ram, final_vram, false, None,
    )
}
