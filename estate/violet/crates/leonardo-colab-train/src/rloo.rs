//! Study X-43 matched online training loops from identical initialization:
//! 1. `OnlineMode::VerifierSft`: Refreshed SFT + Contrastive + Verifier-Selected SFT (matched rollout & verifier budget).
//! 2. `OnlineMode::Rloo`: Direct Online RLOO (`arXiv:2402.14740`) + Continual Prompt Replay (exact `{0,1}` terminal reward).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use tokenizers::Tokenizer;

use crate::data::{
    FlywheelDataset, QWEN_EOS_TOKEN_ID, Rng64, encode_chat_turn, margin_loss_and_weight,
    query_gpu_info, sha256_file,
};
use crate::hf_pull::{load_local_base_model, pull_base_model_subpath, pull_dataset_verified};
use crate::lora::LoraAdamW;
use crate::qwen2::{LoraLoadSpec, Qwen2Model};
use crate::reward::{DispositionCounts, score_rollout};
use crate::train::{TrainConfig, select_device};

const QWEN_EOT_TOKEN_ID: u32 = 151_643;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnlineMode {
    VerifierSft,
    Rloo,
}

#[derive(Clone, Debug)]
pub struct OnlineTrainConfig {
    pub base: TrainConfig,
    pub mode: OnlineMode,
    pub rollout_k: usize,
    pub rollout_temp: f64,
    pub rollout_top_p: f64,
    pub max_new_tokens: usize,
    pub max_prompts_per_epoch: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnlineEpochMetric {
    pub epoch: usize,
    pub prompts_processed: usize,
    pub total_verifier_calls: usize,
    pub pass_at_1: f64,
    pub pass_at_k: f64,
    pub mixed_groups: usize,
    pub zero_var_all_pass: usize,
    pub zero_var_all_fail: usize,
    pub optimizer_steps: usize,
    pub dispositions: DispositionCounts,
    pub elapsed_s: f64,
    pub peak_gpu_mem_mib: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnlineTrainReceipt {
    pub schema: String,
    pub mode: OnlineMode,
    pub backend: String,
    pub gpu_name: String,
    pub gpu_driver: String,
    pub init_source: String,
    pub dataset_source: String,
    pub dataset_sha256: String,
    pub rollout_k: usize,
    pub rollout_temp: f64,
    pub max_new_tokens: usize,
    pub lora_r: usize,
    pub lora_alpha: f64,
    pub trainable_params: usize,
    pub total_optimizer_steps: usize,
    pub total_verifier_calls: usize,
    pub epoch_logs: Vec<OnlineEpochMetric>,
    pub peak_gpu_mem_mib: u64,
    pub merged_weights_file: String,
    pub merged_weights_bytes: u64,
    pub merged_weights_sha256: String,
    pub wall_seconds: f64,
}

pub fn run_online_train(ocfg: &OnlineTrainConfig) -> Result<OnlineTrainReceipt> {
    let cfg = &ocfg.base;
    let t_start = Instant::now();
    let (device, dtype, backend_label) = select_device(cfg.cpu_only)?;
    let (gpu_name, gpu_driver, mut peak_gpu_mib) = query_gpu_info();

    let (dataset_path, dataset_sha, dataset_source) = if let Some(ref lp) = cfg.local_dataset {
        let sha = sha256_file(lp)?;
        if let Some(ref exp) = cfg.expected_dataset_sha256 && &sha != exp {
            bail!("local dataset SHA-256 mismatch: {sha} != {exp}");
        }
        (lp.clone(), sha, lp.display().to_string())
    } else {
        let (p, sha) = pull_dataset_verified(
            &cfg.dataset_repo, &cfg.dataset_file, &cfg.dataset_revision,
            cfg.expected_dataset_sha256.as_deref(), &cfg.cache_dir,
        )?;
        (p, sha, format!("{}:{}", cfg.dataset_repo, cfg.dataset_file))
    };

    let ds: FlywheelDataset = serde_json::from_str(&fs::read_to_string(&dataset_path)?)?;
    let a = &ds.overlap_audit;
    if a.id_overlap_dev != 0 || a.id_overlap_confirm != 0 || a.prose_overlap_dev != 0 || a.prose_overlap_confirm != 0 {
        bail!("dataset overlap audit failed: {a:?}");
    }

    let (assets, init_source) = if let Some(ref ldir) = cfg.local_base_dir {
        (load_local_base_model(ldir)?, ldir.display().to_string())
    } else {
        let a = pull_base_model_subpath(
            &cfg.base_repo, cfg.base_subpath.as_deref(), &cfg.base_revision, &cfg.cache_dir,
        )?;
        let src = match cfg.base_subpath.as_deref() {
            Some(sp) => format!("{}:{sp}", cfg.base_repo),
            None => cfg.base_repo.clone(),
        };
        (a, src)
    };
    let tok = Tokenizer::from_file(&assets.tokenizer_path)
        .map_err(|e| anyhow::anyhow!("loading tokenizer: {e}"))?;

    let mut negs_by_cid: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for p in &ds.contrastive_pairs {
        negs_by_cid.entry(p.cluster_id.as_str()).or_default().push(p.rejected_json.as_str());
    }

    let sys = ds.system_prompt.as_str();
    let mut prompt_recs: Vec<(Vec<u32>, String, String, Vec<String>)> = Vec::with_capacity(ds.accept_examples.len());
    let mut max_prompt_len = 0usize;
    for ex in &ds.accept_examples {
        let pre = [("system", sys), ("user", ex.user_prompt.as_str())];
        let (full_ids, resp_start) = encode_chat_turn(&tok, &pre, &ex.target_json)?;
        if resp_start + ocfg.max_new_tokens + 4 > cfg.max_seq_cap {
            continue;
        }
        max_prompt_len = max_prompt_len.max(resp_start);
        let fallback_negs: Vec<String> = negs_by_cid
            .get(ex.cluster_id.as_str())
            .map(|v| v.iter().map(|s| (*s).to_string()).collect())
            .unwrap_or_default();
        prompt_recs.push((full_ids[..resp_start].to_vec(), ex.target_json.clone(), ex.user_prompt.clone(), fallback_negs));
    }

    let mut rng = Rng64::new(cfg.seed);
    let spec = LoraLoadSpec {
        lora_start_layer: cfg.lora_start_layer,
        lora_r: cfg.lora_r,
        lora_alpha: cfg.lora_alpha,
        max_seq: (max_prompt_len + ocfg.max_new_tokens + 64).max(1024),
        dtype,
    };
    let model = Qwen2Model::load_safetensors_shards(&assets.config_path, &assets.safetensor_paths, spec, &device, &mut rng)?;
    let mut opt = LoraAdamW::new(model.trainable_vars(), 0.01, 1.0)?;
    let trainable_params = opt.trainable_param_count();
    device.synchronize()?;
    peak_gpu_mib = peak_gpu_mib.max(query_gpu_info().2);

    let per_ep = if ocfg.max_prompts_per_epoch > 0 {
        ocfg.max_prompts_per_epoch.min(prompt_recs.len())
    } else {
        prompt_recs.len()
    };
    let est_steps = per_ep.div_ceil(cfg.grad_accum) * cfg.epochs;
    let warmup = (est_steps / 20).max(2);
    let mut opt_step = 0usize;
    let mut total_vcalls = 0usize;
    let mut epoch_logs = Vec::with_capacity(cfg.epochs);
    let eos_ids = [QWEN_EOS_TOKEN_ID, QWEN_EOT_TOKEN_ID];

    for ep in 0..cfg.epochs {
        let ep_t0 = Instant::now();
        let mut order: Vec<usize> = (0..prompt_recs.len()).collect();
        rng.shuffle(&mut order);
        order.truncate(per_ep);

        opt.zero_grad();
        let mut accum_cnt = 0usize;
        let mut ep_steps = 0usize;
        let mut disp = DispositionCounts::default();
        let (mut p1_hits, mut pk_hits, mut mixed, mut all_pass, mut all_fail, mut ep_vcalls) = (0, 0, 0, 0, 0, 0);

        for (step_idx, &rec_i) in order.iter().enumerate() {
            let (ref p_ids, ref gold_json, ref up_text, ref fb_negs) = prompt_recs[rec_i];
            let rollouts = model.sample_k_rollouts(
                p_ids, ocfg.rollout_k, ocfg.max_new_tokens, ocfg.rollout_temp, ocfg.rollout_top_p, &eos_ids, &mut rng,
            )?;

            let mut rewards = Vec::with_capacity(ocfg.rollout_k);
            let mut texts = Vec::with_capacity(ocfg.rollout_k);
            for r_toks in &rollouts {
                let clean: Vec<u32> = r_toks.iter().copied().take_while(|t| !eos_ids.contains(t)).collect();
                let txt = tok.decode(&clean, true).unwrap_or_default();
                let sc = score_rollout(gold_json, &txt);
                disp.record(sc.disposition);
                ep_vcalls += 1;
                total_vcalls += 1;
                rewards.push(sc.reward);
                texts.push(txt);
            }
            let sum_r: f64 = rewards.iter().sum();
            p1_hits += usize::from(rewards[0] > 0.5);
            pk_hits += usize::from(sum_r > 0.5);
            if sum_r <= 0.0 { all_fail += 1; }
            else if (sum_r as usize) >= ocfg.rollout_k { all_pass += 1; }
            else { mixed += 1; }

            let denom = cfg.grad_accum as f64;
            match ocfg.mode {
                OnlineMode::VerifierSft => {
                    let pre = [("system", sys), ("user", up_text.as_str())];
                    let pos_txt = rewards.iter().zip(&texts)
                        .find(|(r, t)| **r > 0.5 && t.trim() != gold_json.as_str())
                        .map(|(_, t)| t.trim().to_string())
                        .unwrap_or_else(|| gold_json.clone());
                    let neg_txt = rewards.iter().zip(&texts)
                        .find(|(r, _)| **r <= 0.5)
                        .map(|(_, t)| t.trim().to_string())
                        .filter(|t| !t.is_empty())
                        .or_else(|| fb_negs.get((step_idx + ep) % fb_negs.len().max(1)).cloned());
                    let (pos_ids, pos_st) = encode_chat_turn(&tok, &pre, &pos_txt)?;
                    let (s_pos, g_pos_raw) = model.sequence_mean_logprob_and_grads(&pos_ids, pos_st, cfg.chunk_tokens)?;
                    let g_pos = opt.extract_var_grads(&g_pos_raw)?;
                    drop(g_pos_raw);
                    if let Some(nt) = neg_txt {
                        let (neg_ids, neg_st) = encode_chat_turn(&tok, &pre, &nt)?;
                        if neg_ids.len() <= cfg.max_seq_cap {
                            let (s_neg, g_neg_raw) = model.sequence_mean_logprob_and_grads(&neg_ids, neg_st, cfg.chunk_tokens)?;
                            let g_neg = opt.extract_var_grads(&g_neg_raw)?;
                            drop(g_neg_raw);
                            let (_, p_err) = margin_loss_and_weight(s_pos, s_neg, cfg.margin_beta, cfg.margin_gamma);
                            let w_pos = -(1.0 + cfg.contrastive_weight * cfg.margin_beta * p_err) / denom;
                            let w_neg = (cfg.contrastive_weight * cfg.margin_beta * p_err) / denom;
                            opt.accumulate_extracted(&g_pos, w_pos)?;
                            opt.accumulate_extracted(&g_neg, w_neg)?;
                        } else {
                            opt.accumulate_extracted(&g_pos, -1.0 / denom)?;
                        }
                    } else {
                        opt.accumulate_extracted(&g_pos, -1.0 / denom)?;
                    }
                    accum_cnt += 1;
                }
                OnlineMode::Rloo => {
                    if sum_r > 0.0 && (sum_r as usize) < ocfg.rollout_k {
                        let km1 = (ocfg.rollout_k - 1).max(1) as f64;
                        let kf = ocfg.rollout_k as f64;
                        for (r_toks, &r_i) in rollouts.iter().zip(&rewards) {
                            let adv = r_i - (sum_r - r_i) / km1;
                            if adv.abs() < 1e-6 || r_toks.is_empty() { continue; }
                            let mut seq = Vec::with_capacity(p_ids.len() + r_toks.len());
                            seq.extend_from_slice(p_ids);
                            seq.extend_from_slice(r_toks);
                            let (_, g_raw) = model.sequence_mean_logprob_and_grads(&seq, p_ids.len(), cfg.chunk_tokens)?;
                            let g_ex = opt.extract_var_grads(&g_raw)?;
                            drop(g_raw);
                            opt.accumulate_extracted(&g_ex, -adv / (kf * denom))?;
                        }
                        accum_cnt += 1;
                    }
                }
            }

            if accum_cnt >= cfg.grad_accum || (step_idx + 1 == order.len() && accum_cnt > 0) {
                let cur_lr = if opt_step < warmup {
                    cfg.lr_max * ((opt_step + 1) as f64 / warmup as f64)
                } else {
                    let prog = ((opt_step - warmup) as f64 / (est_steps - warmup).max(1) as f64).min(1.0);
                    cfg.lr_min + 0.5 * (cfg.lr_max - cfg.lr_min) * (1.0 + (std::f64::consts::PI * prog).cos())
                };
                opt.step(cur_lr)?;
                device.synchronize()?;
                opt_step += 1;
                ep_steps += 1;
                accum_cnt = 0;
            }
            if (step_idx + 1).is_multiple_of(32) || step_idx + 1 == order.len() {
                peak_gpu_mib = peak_gpu_mib.max(query_gpu_info().2);
                let done = step_idx + 1;
                eprintln!(
                    "[x43 {:?} ep {}/{}] prompt {}/{} steps={} pass@1={:.3} pass@{}={:.3} mixed={} all_pass={} all_fail={} ({:.1} ms/p, gpu={} MiB)",
                    ocfg.mode, ep + 1, cfg.epochs, done, order.len(), opt_step,
                    p1_hits as f64 / done as f64, ocfg.rollout_k, pk_hits as f64 / done as f64,
                    mixed, all_pass, all_fail, ep_t0.elapsed().as_secs_f64() * 1000.0 / done as f64, peak_gpu_mib
                );
            }
        }
        let n = order.len().max(1) as f64;
        epoch_logs.push(OnlineEpochMetric {
            epoch: ep + 1, prompts_processed: order.len(), total_verifier_calls: ep_vcalls,
            pass_at_1: (p1_hits as f64 / n * 1e5).round() / 1e5,
            pass_at_k: (pk_hits as f64 / n * 1e5).round() / 1e5,
            mixed_groups: mixed, zero_var_all_pass: all_pass, zero_var_all_fail: all_fail,
            optimizer_steps: ep_steps, dispositions: disp,
            elapsed_s: (ep_t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            peak_gpu_mem_mib: peak_gpu_mib,
        });
    }

    if cfg.out_dir.exists() { fs::remove_dir_all(&cfg.out_dir)?; }
    fs::create_dir_all(&cfg.out_dir)?;
    let out_st: PathBuf = cfg.out_dir.join("model.safetensors");
    let (_, merged_bytes, merged_sha, _) = model.save_merged_safetensors(&assets.safetensor_paths, &out_st)?;
    for (fname, src) in &assets.aux_files {
        fs::copy(src, cfg.out_dir.join(fname))?;
    }
    let receipt = OnlineTrainReceipt {
        schema: "violet-x43-colab-online-train-receipt-v1".into(),
        mode: ocfg.mode, backend: backend_label.into(), gpu_name, gpu_driver, init_source,
        dataset_source, dataset_sha256: dataset_sha, rollout_k: ocfg.rollout_k, rollout_temp: ocfg.rollout_temp,
        max_new_tokens: ocfg.max_new_tokens, lora_r: cfg.lora_r, lora_alpha: cfg.lora_alpha,
        trainable_params, total_optimizer_steps: opt_step, total_verifier_calls: total_vcalls,
        epoch_logs, peak_gpu_mem_mib: peak_gpu_mib, merged_weights_file: out_st.display().to_string(),
        merged_weights_bytes: merged_bytes, merged_weights_sha256: merged_sha,
        wall_seconds: (t_start.elapsed().as_secs_f64() * 100.0).round() / 100.0,
    };
    let raw = serde_json::to_string_pretty(&receipt)? + "\n";
    fs::write(cfg.out_dir.join("train_receipt.json"), &raw)?;
    println!("{raw}");
    Ok(receipt)
}
