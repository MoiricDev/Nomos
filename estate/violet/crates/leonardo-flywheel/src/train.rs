//! Pure-Rust Candle CUDA Contrastive `(Accept, ViolationReport)` LoRA trainer for Study X-37.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use candle_core::{DType, Device};
use leonardo_lexical::flywheel::TrainFlywheelDataset;
use tokenizers::Tokenizer;

use crate::lora::LoraAdamW;
use crate::qwen2::{LoraLoadSpec, Qwen2Model};
use crate::sys_metrics::{
    MIB, Rng64, current_cgroup_dir, sample_dmem_bytes, sha256_file, wait_vram_zero,
};
pub use crate::train_data::{
    EpochMetric, QWEN_EOS_TOKEN_ID, TrainReceipt, encode_chat_turn, margin_loss_and_weight,
};
use crate::train_data::build_records;

pub const BASE_MODEL_DIR: &str = "/data/violet/models/qwen2.5-coder-0.5b-instruct";
pub const EXPECTED_BASE_SHA256: &str =
    "f9523886352217ded3aeeef552b381af79d568c6d49a4b9e423288cea56b0a44";
pub const VRAM_SOFT_CAP_BYTES: u64 = 3400 * MIB;

const AUX_FILES: &[&str] = &[
    "config.json",
    "generation_config.json",
    "tokenizer.json",
    "tokenizer_config.json",
    "vocab.json",
    "merges.txt",
    "special_tokens_map.json",
];

fn select_training_device() -> Result<(Device, &'static str)> {
    #[cfg(feature = "cuda")]
    {
        use anyhow::Context;
        Ok((
            Device::new_cuda(0).context("initializing Candle CUDA device 0")?,
            "candle-cuda-bf16-f32lora",
        ))
    }
    #[cfg(not(feature = "cuda"))]
    {
        bail!("train-lora requires compiling leonardo-flywheel with --features cuda")
    }
}

pub fn run_train_lora(
    flywheel_path: &Path,
    expected_flywheel_sha: &str,
    merged_dir: &Path,
    receipt_path: &Path,
) -> Result<TrainReceipt> {
    let t_start = Instant::now();
    let actual_flywheel_sha = sha256_file(flywheel_path)?;
    if actual_flywheel_sha != expected_flywheel_sha {
        bail!("train_flywheel.json sha256 mismatch: {actual_flywheel_sha} != {expected_flywheel_sha}");
    }
    let base_dir = Path::new(BASE_MODEL_DIR);
    let base_st = base_dir.join("model.safetensors");
    let actual_base_sha = sha256_file(&base_st)?;
    if actual_base_sha != EXPECTED_BASE_SHA256 {
        bail!("base weights sha256 mismatch: {actual_base_sha} != {EXPECTED_BASE_SHA256}");
    }

    let ds: TrainFlywheelDataset = serde_json::from_str(&fs::read_to_string(flywheel_path)?)?;
    let a = &ds.overlap_audit;
    if ds.schema != "violet-x37-train-flywheel-v1"
        || a.train_count != 512
        || a.id_overlap_dev != 0
        || a.id_overlap_confirm != 0
        || a.prose_overlap_dev != 0
        || a.prose_overlap_confirm != 0
    {
        bail!("train flywheel overlap audit failed: {a:?}");
    }

    let tok = Tokenizer::from_file(base_dir.join("tokenizer.json"))
        .map_err(|e| anyhow::anyhow!("loading tokenizer.json: {e}"))?;
    let (singles, repairs, max_seq) = build_records(&ds, &tok)?;
    let cg_dir = current_cgroup_dir();
    let mut peak_dmem = sample_dmem_bytes(cg_dir.as_deref());

    let check_vram = |peak: &mut u64| -> Result<()> {
        let cur = sample_dmem_bytes(cg_dir.as_deref());
        *peak = (*peak).max(cur);
        if cur > VRAM_SOFT_CAP_BYTES {
            bail!(
                "dmem VRAM exceeded 3,400 MiB guard: {:.1} MiB",
                cur as f64 / MIB as f64
            );
        }
        Ok(())
    };

    // Top 6 transformer layers (18..24) with F32 LoRA (r=16, alpha=32); layers 0..18 detached!
    let lora_start = 18usize;
    let lora_r = 16usize;
    let lora_alpha = 32.0f64;
    let mut rng = Rng64::new(42);
    let spec = LoraLoadSpec {
        lora_start_layer: lora_start,
        lora_r,
        lora_alpha,
        max_seq: (max_seq + 32).max(1024),
        dtype: DType::BF16,
    };

    type SchedItem<'a> = (&'a [u32], usize, Option<(&'a [u32], usize)>);

    let (backend_label, epoch_logs, trainable_params, total_opt_steps, merged_meta) = {
        let (device, backend_label) = select_training_device()?;
        let model = Qwen2Model::load_safetensors(base_dir, spec, &device, &mut rng)?;
        let mut opt = LoraAdamW::new(model.trainable_vars(), 0.01, 1.0)?;
        let trainable_params = opt.trainable_param_count();
        device.synchronize()?;
        check_vram(&mut peak_dmem)?;
        eprintln!(
            "[x37 rust train] loaded model: trainable_params={} dmem={:.1} MiB",
            trainable_params,
            peak_dmem as f64 / MIB as f64
        );

        let epochs = 3usize;
        let grad_accum = 8usize;
        let max_repairs_per_epoch = 128usize;
        let lr_max = 2.5e-4f64;
        let lr_min = 1.0e-5f64;
        let contrast_w = 0.35f64;
        let beta = 2.0f64;
        let gamma = 0.5f64;

        let per_ep = singles.len() + max_repairs_per_epoch.min(repairs.len());
        let total_steps = per_ep.div_ceil(grad_accum) * epochs;
        let warmup = (total_steps / 20).max(4);
        let mut opt_step = 0usize;
        let mut logs = Vec::with_capacity(epochs);

        for ep in 0..epochs {
            let ep_t0 = Instant::now();
            let mut sched: Vec<SchedItem<'_>> = Vec::with_capacity(per_ep);
            for s in &singles {
                let neg = if s.negs.is_empty() {
                    None
                } else {
                    let (ref n_ids, n_st) = s.negs[ep % s.negs.len()];
                    Some((n_ids.as_slice(), n_st))
                };
                sched.push((s.pos_ids.as_slice(), s.pos_start, neg));
            }
            let mut rep_idx: Vec<usize> = (0..repairs.len()).collect();
            rng.shuffle(&mut rep_idx);
            for &ri in rep_idx.iter().take(max_repairs_per_epoch) {
                let vs = &repairs[ri].variants;
                let (ref p_ids, p_st, ref n_ids, n_st) = vs[ep % vs.len()];
                sched.push((p_ids.as_slice(), p_st, Some((n_ids.as_slice(), n_st))));
            }
            rng.shuffle(&mut sched);

            opt.zero_grad();
            let (mut sft_sum, mut margin_sum) = (0.0f64, 0.0f64);
            let (mut hits, mut m_cnt, mut accum_cnt) = (0usize, 0usize, 0usize);

            for (idx, (p_ids, p_st, neg_opt)) in sched.iter().enumerate() {
                let remaining = sched.len() - (idx - accum_cnt);
                let denom = grad_accum.min(remaining) as f64;

                let (s_pos, g_pos_raw) = model.sequence_mean_logprob_and_grads(p_ids, *p_st, 16)?;
                let g_pos = opt.extract_var_grads(&g_pos_raw)?;
                drop(g_pos_raw);
                device.synchronize()?;
                if ep == 0 && idx == 0 {
                    check_vram(&mut peak_dmem)?;
                    eprintln!(
                        "[x37 rust train] step 0 pos ok (seq={}, resp={}) dmem={:.1} MiB",
                        p_ids.len(),
                        p_ids.len() - *p_st,
                        peak_dmem as f64 / MIB as f64
                    );
                }
                sft_sum += -s_pos;

                if let Some((n_ids, n_st)) = neg_opt {
                    let (s_neg, g_neg_raw) =
                        model.sequence_mean_logprob_and_grads(n_ids, *n_st, 16)?;
                    let g_neg = opt.extract_var_grads(&g_neg_raw)?;
                    drop(g_neg_raw);
                    device.synchronize()?;

                    let (mloss, p_err) = margin_loss_and_weight(s_pos, s_neg, beta, gamma);
                    margin_sum += mloss;
                    hits += usize::from(s_pos > s_neg);
                    m_cnt += 1;

                    let w_pos = -(1.0 + contrast_w * beta * p_err) / denom;
                    let w_neg = (contrast_w * beta * p_err) / denom;
                    opt.accumulate_extracted(&g_pos, w_pos)?;
                    opt.accumulate_extracted(&g_neg, w_neg)?;
                } else {
                    opt.accumulate_extracted(&g_pos, -1.0 / denom)?;
                }

                accum_cnt += 1;
                if accum_cnt == grad_accum || idx + 1 == sched.len() {
                    let cur_lr = if opt_step < warmup {
                        lr_max * ((opt_step + 1) as f64 / warmup as f64)
                    } else {
                        let prog = ((opt_step - warmup) as f64
                            / (total_steps - warmup).max(1) as f64)
                            .min(1.0);
                        lr_min
                            + 0.5 * (lr_max - lr_min) * (1.0 + (std::f64::consts::PI * prog).cos())
                    };
                    opt.step(cur_lr)?;
                    device.synchronize()?;
                    opt_step += 1;
                    accum_cnt = 0;
                    check_vram(&mut peak_dmem)?;
                }
            }
            let row = EpochMetric {
                epoch: ep + 1,
                examples: sched.len(),
                mean_sft_loss: (sft_sum / sched.len() as f64 * 1e5).round() / 1e5,
                mean_margin_loss: (margin_sum / m_cnt.max(1) as f64 * 1e5).round() / 1e5,
                contrastive_pair_acc: (hits as f64 / m_cnt.max(1) as f64 * 1e5).round() / 1e5,
                elapsed_s: (ep_t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
                peak_dmem_mib: (peak_dmem as f64 / MIB as f64 * 100.0).round() / 100.0,
            };
            eprintln!("[x37 rust train] {}", serde_json::to_string(&row)?);
            logs.push(row);
        }

        if merged_dir.exists() {
            fs::remove_dir_all(merged_dir)?;
        }
        fs::create_dir_all(merged_dir)?;
        let out_st = merged_dir.join("model.safetensors");
        let meta = model.save_merged_safetensors(&base_st, &out_st)?;
        for aux in AUX_FILES {
            let src = base_dir.join(aux);
            if src.is_file() {
                fs::copy(&src, merged_dir.join(aux))?;
            }
        }
        (backend_label, logs, trainable_params, opt_step, meta)
    };

    let final_dmem = wait_vram_zero(cg_dir.as_deref(), Duration::from_secs(3));
    let (tensor_count, merged_bytes, merged_sha, merged_linear_count) = merged_meta;
    let receipt = TrainReceipt {
        schema: "violet-x37-rust-lora-train-receipt-v1".into(),
        backend: backend_label.into(),
        base_model_dir: BASE_MODEL_DIR.into(),
        base_weights_sha256: actual_base_sha,
        train_flywheel_path: flywheel_path.display().to_string(),
        train_flywheel_sha256: actual_flywheel_sha,
        lora_layer_range: format!("{lora_start}..24"),
        lora_r,
        lora_alpha,
        trainable_params,
        merged_linear_count,
        epochs: 3,
        grad_accum: 8,
        total_optimizer_steps: total_opt_steps,
        epoch_logs,
        peak_dmem_bytes: peak_dmem,
        peak_dmem_mib: (peak_dmem as f64 / MIB as f64 * 100.0).round() / 100.0,
        final_dmem_bytes: final_dmem,
        merged_dir: merged_dir.display().to_string(),
        merged_weights_file: merged_dir.join("model.safetensors").display().to_string(),
        merged_weights_bytes: merged_bytes,
        merged_weights_sha256: merged_sha,
        tensor_count,
        wall_seconds: (t_start.elapsed().as_secs_f64() * 100.0).round() / 100.0,
    };
    let raw = serde_json::to_string_pretty(&receipt)? + "\n";
    if let Some(parent) = receipt_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(receipt_path, &raw)?;
    fs::write(merged_dir.join("train_receipt.json"), &raw)?;
    Ok(receipt)
}
