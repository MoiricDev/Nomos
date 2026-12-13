//! Contrastive `(Accept, ViolationReport)` full-depth LoRA training loop for Colab L4/A100/H100.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Result, bail};
use candle_core::{DType, Device};
use tokenizers::Tokenizer;

use crate::data::{
    ColabTrainReceipt, EpochMetric, FlywheelDataset, Rng64, build_records, margin_loss_and_weight,
    query_gpu_info, sha256_file,
};
use crate::hf_pull::{load_local_base_model, pull_base_model_subpath, pull_dataset_verified};
use crate::lora::LoraAdamW;
use crate::qwen2::{LoraLoadSpec, Qwen2Model};

#[derive(Clone, Debug)]
pub struct TrainConfig {
    pub base_repo: String,
    pub base_subpath: Option<String>,
    pub base_revision: String,
    pub local_base_dir: Option<PathBuf>,
    pub dataset_repo: String,
    pub dataset_file: String,
    pub dataset_revision: String,
    pub expected_dataset_sha256: Option<String>,
    pub local_dataset: Option<PathBuf>,
    pub out_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub lora_start_layer: usize,
    pub lora_r: usize,
    pub lora_alpha: f64,
    pub epochs: usize,
    pub grad_accum: usize,
    pub max_repairs_per_epoch: usize,
    pub lr_max: f64,
    pub lr_min: f64,
    pub contrastive_weight: f64,
    pub contrastive_every: usize,
    pub margin_beta: f64,
    pub margin_gamma: f64,
    pub chunk_tokens: usize,
    pub max_seq_cap: usize,
    pub seed: u64,
    pub cpu_only: bool,
}

pub(crate) fn select_device(cpu_only: bool) -> Result<(Device, DType, &'static str)> {
    if cpu_only {
        return Ok((Device::Cpu, DType::F32, "candle-cpu-f32-lora"));
    }
    #[cfg(feature = "cuda")]
    {
        use anyhow::Context;
        Ok((
            Device::new_cuda(0).context("initializing Candle CUDA device 0")?,
            DType::BF16,
            "candle-cuda-bf16-f32lora",
        ))
    }
    #[cfg(not(feature = "cuda"))]
    {
        bail!("binary compiled without `--features cuda` (pass `--cpu-only` for CPU smoke tests)")
    }
}

pub fn run_colab_train(cfg: &TrainConfig) -> Result<ColabTrainReceipt> {
    let t_start = Instant::now();
    let (device, dtype, backend_label) = select_device(cfg.cpu_only)?;
    let (gpu_name, gpu_driver, mut peak_gpu_mib) = query_gpu_info();
    eprintln!(
        "[x39 colab-train] device={backend_label} gpu={gpu_name} driver={gpu_driver} mem={peak_gpu_mib} MiB"
    );

    let (dataset_path, dataset_sha, dataset_source) = if let Some(ref lp) = cfg.local_dataset {
        let sha = sha256_file(lp)?;
        if let Some(ref exp) = cfg.expected_dataset_sha256
            && &sha != exp
        {
            bail!("local dataset SHA-256 mismatch: {sha} != {exp}");
        }
        (lp.clone(), sha, lp.display().to_string())
    } else {
        let (p, sha) = pull_dataset_verified(
            &cfg.dataset_repo,
            &cfg.dataset_file,
            &cfg.dataset_revision,
            cfg.expected_dataset_sha256.as_deref(),
            &cfg.cache_dir,
        )?;
        (p, sha, format!("{}:{}", cfg.dataset_repo, cfg.dataset_file))
    };

    let ds: FlywheelDataset = serde_json::from_str(&fs::read_to_string(&dataset_path)?)?;
    let a = &ds.overlap_audit;
    if a.id_overlap_dev != 0
        || a.id_overlap_confirm != 0
        || a.prose_overlap_dev != 0
        || a.prose_overlap_confirm != 0
    {
        bail!("dataset overlap audit failed: {a:?}");
    }
    eprintln!(
        "[x39 colab-train] dataset ok: schema={} sha={:.12} accept={} pairs={}",
        ds.schema,
        dataset_sha,
        ds.accept_examples.len(),
        ds.contrastive_pairs.len()
    );

    let assets = if let Some(ref ldir) = cfg.local_base_dir {
        load_local_base_model(ldir)?
    } else {
        pull_base_model_subpath(
            &cfg.base_repo,
            cfg.base_subpath.as_deref(),
            &cfg.base_revision,
            &cfg.cache_dir,
        )?
    };
    let tok = Tokenizer::from_file(&assets.tokenizer_path)
        .map_err(|e| anyhow::anyhow!("loading tokenizer: {e}"))?;
    let (singles, repairs, max_seq) = build_records(&ds, &tok, cfg.max_seq_cap)?;
    eprintln!(
        "[x39 colab-train] tokenized: singles={} repairs={} max_seq={} (cap={})",
        singles.len(),
        repairs.len(),
        max_seq,
        cfg.max_seq_cap
    );

    let mut rng = Rng64::new(cfg.seed);
    let spec = LoraLoadSpec {
        lora_start_layer: cfg.lora_start_layer,
        lora_r: cfg.lora_r,
        lora_alpha: cfg.lora_alpha,
        max_seq: (max_seq + 32).max(1024),
        dtype,
    };
    let model = Qwen2Model::load_safetensors_shards(
        &assets.config_path,
        &assets.safetensor_paths,
        spec,
        &device,
        &mut rng,
    )?;
    let num_layers = model.cfg.num_hidden_layers;
    let hidden_size = model.cfg.hidden_size;
    let mut opt = LoraAdamW::new(model.trainable_vars(), 0.01, 1.0)?;
    let trainable_params = opt.trainable_param_count();
    device.synchronize()?;
    peak_gpu_mib = peak_gpu_mib.max(query_gpu_info().2);
    eprintln!(
        "[x39 colab-train] loaded {} ({} layers, hidden={}, lora={}..{}, trainable_params={}) gpu_mem={} MiB",
        cfg.base_repo,
        num_layers,
        hidden_size,
        cfg.lora_start_layer,
        num_layers,
        trainable_params,
        peak_gpu_mib
    );

    type SchedItem<'a> = (&'a [u32], usize, Option<(&'a [u32], usize)>);
    let per_ep = singles.len() + cfg.max_repairs_per_epoch.min(repairs.len());
    let total_steps = per_ep.div_ceil(cfg.grad_accum) * cfg.epochs;
    let warmup = (total_steps / 20).max(4);
    let mut opt_step = 0usize;
    let mut epoch_logs = Vec::with_capacity(cfg.epochs);

    for ep in 0..cfg.epochs {
        let ep_t0 = Instant::now();
        let mut sched: Vec<SchedItem<'_>> = Vec::with_capacity(per_ep);
        let c_every = cfg.contrastive_every.max(1);
        for (si, s) in singles.iter().enumerate() {
            let neg = if s.negs.is_empty() || !(si + ep).is_multiple_of(c_every) {
                None
            } else {
                let (ref n_ids, n_st) = s.negs[(si + ep * 3) % s.negs.len()];
                Some((n_ids.as_slice(), n_st))
            };
            sched.push((s.pos_ids.as_slice(), s.pos_start, neg));
        }
        let mut rep_idx: Vec<usize> = (0..repairs.len()).collect();
        rng.shuffle(&mut rep_idx);
        for (rj, &ri) in rep_idx.iter().take(cfg.max_repairs_per_epoch).enumerate() {
            let vs = &repairs[ri].variants;
            let (ref p_ids, p_st, ref n_ids, n_st) = vs[(ri + ep) % vs.len()];
            let neg = if (rj + ep).is_multiple_of(c_every) {
                Some((n_ids.as_slice(), n_st))
            } else {
                None
            };
            sched.push((p_ids.as_slice(), p_st, neg));
        }
        rng.shuffle(&mut sched);

        opt.zero_grad();
        let (mut sft_sum, mut margin_sum) = (0.0f64, 0.0f64);
        let (mut hits, mut m_cnt, mut accum_cnt) = (0usize, 0usize, 0usize);

        for (idx, (p_ids, p_st, neg_opt)) in sched.iter().enumerate() {
            let remaining = sched.len() - (idx - accum_cnt);
            let denom = cfg.grad_accum.min(remaining) as f64;

            let (s_pos, g_pos_raw) =
                model.sequence_mean_logprob_and_grads(p_ids, *p_st, cfg.chunk_tokens)?;
            let g_pos = opt.extract_var_grads(&g_pos_raw)?;
            drop(g_pos_raw);
            sft_sum += -s_pos;

            if let Some((n_ids, n_st)) = neg_opt {
                let (s_neg, g_neg_raw) =
                    model.sequence_mean_logprob_and_grads(n_ids, *n_st, cfg.chunk_tokens)?;
                let g_neg = opt.extract_var_grads(&g_neg_raw)?;
                drop(g_neg_raw);

                let (mloss, p_err) =
                    margin_loss_and_weight(s_pos, s_neg, cfg.margin_beta, cfg.margin_gamma);
                margin_sum += mloss;
                hits += usize::from(s_pos > s_neg);
                m_cnt += 1;

                let w_pos = -(1.0 + cfg.contrastive_weight * cfg.margin_beta * p_err) / denom;
                let w_neg = (cfg.contrastive_weight * cfg.margin_beta * p_err) / denom;
                opt.accumulate_extracted(&g_pos, w_pos)?;
                opt.accumulate_extracted(&g_neg, w_neg)?;
            } else {
                opt.accumulate_extracted(&g_pos, -1.0 / denom)?;
            }

            accum_cnt += 1;
            if accum_cnt == cfg.grad_accum || idx + 1 == sched.len() {
                let cur_lr = if opt_step < warmup {
                    cfg.lr_max * ((opt_step + 1) as f64 / warmup as f64)
                } else {
                    let prog = ((opt_step - warmup) as f64
                        / (total_steps - warmup).max(1) as f64)
                        .min(1.0);
                    cfg.lr_min
                        + 0.5
                            * (cfg.lr_max - cfg.lr_min)
                            * (1.0 + (std::f64::consts::PI * prog).cos())
                };
                opt.step(cur_lr)?;
                device.synchronize()?;
                opt_step += 1;
                accum_cnt = 0;

                if opt_step == 1 || opt_step.is_multiple_of(16) {
                    peak_gpu_mib = peak_gpu_mib.max(query_gpu_info().2);
                    let done = idx + 1;
                    let el = ep_t0.elapsed().as_secs_f64();
                    let ms_per_ex = el * 1000.0 / (done as f64);
                    eprintln!(
                        "[x39 ep {}/{}] ex {}/{} step {}/{} sft={:.4} margin={:.4} pair_acc={:.3} lr={:.2e} ({:.1} ms/ex, gpu={} MiB)",
                        ep + 1,
                        cfg.epochs,
                        done,
                        sched.len(),
                        opt_step,
                        total_steps,
                        sft_sum / done as f64,
                        margin_sum / m_cnt.max(1) as f64,
                        hits as f64 / m_cnt.max(1) as f64,
                        cur_lr,
                        ms_per_ex,
                        peak_gpu_mib
                    );
                }
            }
        }
        peak_gpu_mib = peak_gpu_mib.max(query_gpu_info().2);
        let row = EpochMetric {
            epoch: ep + 1,
            examples: sched.len(),
            mean_sft_loss: (sft_sum / sched.len().max(1) as f64 * 1e5).round() / 1e5,
            mean_margin_loss: (margin_sum / m_cnt.max(1) as f64 * 1e5).round() / 1e5,
            contrastive_pair_acc: (hits as f64 / m_cnt.max(1) as f64 * 1e5).round() / 1e5,
            elapsed_s: (ep_t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            peak_gpu_mem_mib: peak_gpu_mib,
        };
        eprintln!("[x39 epoch-done] {}", serde_json::to_string(&row)?);
        epoch_logs.push(row);
    }

    if cfg.out_dir.exists() {
        fs::remove_dir_all(&cfg.out_dir)?;
    }
    fs::create_dir_all(&cfg.out_dir)?;
    let out_st = cfg.out_dir.join("model.safetensors");
    let (tensor_count, merged_bytes, merged_sha, merged_linear_count) =
        model.save_merged_safetensors(&assets.safetensor_paths, &out_st)?;
    for (fname, src) in &assets.aux_files {
        fs::copy(src, cfg.out_dir.join(fname))?;
    }

    let receipt = ColabTrainReceipt {
        schema: "violet-x39-colab-lora-train-receipt-v1".into(),
        backend: backend_label.into(),
        gpu_name,
        gpu_driver,
        base_repo: cfg.base_repo.clone(),
        base_revision: assets.resolved_revision,
        base_num_layers: num_layers,
        base_hidden_size: hidden_size,
        dataset_source,
        dataset_schema: ds.schema,
        dataset_sha256: dataset_sha,
        dataset_accept_count: ds.accept_examples.len(),
        lora_layer_range: format!("{}..{num_layers}", cfg.lora_start_layer),
        lora_r: cfg.lora_r,
        lora_alpha: cfg.lora_alpha,
        trainable_params,
        merged_linear_count,
        epochs: cfg.epochs,
        grad_accum: cfg.grad_accum,
        lr_max: cfg.lr_max,
        contrastive_weight: cfg.contrastive_weight,
        margin_beta: cfg.margin_beta,
        margin_gamma: cfg.margin_gamma,
        total_optimizer_steps: opt_step,
        epoch_logs,
        peak_gpu_mem_mib: peak_gpu_mib,
        merged_weights_file: out_st.display().to_string(),
        merged_weights_bytes: merged_bytes,
        merged_weights_sha256: merged_sha,
        tensor_count,
        wall_seconds: (t_start.elapsed().as_secs_f64() * 100.0).round() / 100.0,
    };
    let raw = serde_json::to_string_pretty(&receipt)? + "\n";
    fs::write(cfg.out_dir.join("train_receipt.json"), &raw)?;
    println!("{raw}");
    Ok(receipt)
}
