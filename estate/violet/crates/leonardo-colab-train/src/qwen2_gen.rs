//! Fast detached KV-cached batched autoregressive rollout sampler (`B = K`) for `Qwen2Model`.

use anyhow::{Context, Result, bail};
use candle_core::{DType, Tensor};
use candle_nn::ops::rms_norm_slow;

use crate::data::Rng64;
use crate::lora::LoraLinear;
use crate::qwen2::{Qwen2Layer, Qwen2Model};
use crate::qwen2_merge::{apply_rope, repeat_kv};

struct LayerKvCache {
    k: Tensor,
    v: Tensor,
}

fn lora_eval_forward(proj: &LoraLinear, x: &Tensor) -> Result<Tensor> {
    let dims = x.dims();
    let last = *dims.last().context("empty input dims")?;
    let leading: usize = dims[..dims.len() - 1].iter().product();
    let x2 = x.detach().reshape((leading, last))?.contiguous()?;
    let mut out = x2.matmul(&proj.w_t)?;
    if let Some(ref l) = proj.lora {
        let a_t = l.a.as_tensor().detach().t()?;
        let b_t = l.b.as_tensor().detach().t()?;
        let delta = (x2.to_dtype(DType::F32)?.matmul(&a_t)?.matmul(&b_t)? * l.scale)?
            .to_dtype(x.dtype())?;
        out = (out + delta)?;
    }
    if let Some(ref bias) = proj.bias {
        out = out.broadcast_add(bias)?;
    }
    let mut out_dims = dims[..dims.len() - 1].to_vec();
    out_dims.push(proj.out_features);
    Ok(out.reshape(out_dims)?)
}

fn layer_step_eval(
    layer: &Qwen2Layer,
    x: &Tensor,
    cos: &Tensor,
    sin: &Tensor,
    mask_opt: Option<&Tensor>,
    cache: Option<&mut LayerKvCache>,
) -> Result<(Tensor, Option<LayerKvCache>)> {
    let (b, seq, hidden) = x.dims3()?;
    let h = rms_norm_slow(x, &layer.input_ln, layer.eps)?;
    let q = lora_eval_forward(&layer.q_proj, &h)?
        .reshape((b, seq, layer.num_heads, layer.head_dim))?
        .transpose(1, 2)?
        .contiguous()?;
    let k_new = lora_eval_forward(&layer.k_proj, &h)?
        .reshape((b, seq, layer.num_kv_heads, layer.head_dim))?
        .transpose(1, 2)?
        .contiguous()?;
    let v_new = lora_eval_forward(&layer.v_proj, &h)?
        .reshape((b, seq, layer.num_kv_heads, layer.head_dim))?
        .transpose(1, 2)?
        .contiguous()?;

    let q = apply_rope(&q, cos, sin)?;
    let k_new = apply_rope(&k_new, cos, sin)?;

    let (k_full, v_full, new_cache) = match cache {
        Some(c) => {
            let kf = Tensor::cat(&[&c.k, &k_new], 2)?;
            let vf = Tensor::cat(&[&c.v, &v_new], 2)?;
            c.k = kf.clone();
            c.v = vf.clone();
            (kf, vf, None)
        }
        None => (k_new.clone(), v_new.clone(), Some(LayerKvCache { k: k_new, v: v_new })),
    };

    let n_rep = layer.num_heads / layer.num_kv_heads;
    let k_rep = repeat_kv(&k_full, n_rep)?;
    let v_rep = repeat_kv(&v_full, n_rep)?;

    let scale = 1.0 / (layer.head_dim as f64).sqrt();
    let mut scores = (q.matmul(&k_rep.t()?)? * scale)?.to_dtype(DType::F32)?;
    if let Some(m) = mask_opt {
        scores = scores.broadcast_add(m)?;
    }
    let probs = candle_nn::ops::softmax_last_dim(&scores)?.to_dtype(v_rep.dtype())?;
    let attn = probs
        .matmul(&v_rep)?
        .transpose(1, 2)?
        .contiguous()?
        .reshape((b, seq, hidden))?;
    let x = (x + lora_eval_forward(&layer.o_proj, &attn)?)?;

    let h2 = rms_norm_slow(&x, &layer.post_ln, layer.eps)?;
    let gate = lora_eval_forward(&layer.gate_proj, &h2)?.silu()?;
    let up = lora_eval_forward(&layer.up_proj, &h2)?;
    let mlp = lora_eval_forward(&layer.down_proj, &(gate * up)?)?;
    Ok(((x + mlp)?.detach(), new_cache))
}

impl Qwen2Model {
    /// Sample `k` independent on-policy rollouts in parallel using a detached KV cache.
    /// Returns `k` token vectors (each ending in EOS when terminated early).
    #[allow(clippy::too_many_arguments)]
    pub fn sample_k_rollouts(
        &self,
        prompt_ids: &[u32],
        k: usize,
        max_new_tokens: usize,
        temperature: f64,
        top_p: f64,
        eos_ids: &[u32],
        rng: &mut Rng64,
    ) -> Result<Vec<Vec<u32>>> {
        if prompt_ids.is_empty() || k == 0 || max_new_tokens == 0 {
            bail!("invalid sample_k_rollouts parameters");
        }
        let p_len = prompt_ids.len();
        let id_t = Tensor::from_slice(prompt_ids, p_len, &self.device)?;
        let mut h = self
            .embed_tokens
            .index_select(&id_t, 0)?
            .reshape((1, p_len, self.cfg.hidden_size))?
            .detach();
        let (cos, sin, mask) = self.rotary.slice(p_len)?;
        let mut caches: Vec<LayerKvCache> = Vec::with_capacity(self.layers.len());
        for layer in &self.layers {
            let (next_h, c_opt) = layer_step_eval(layer, &h, &cos, &sin, Some(&mask), None)?;
            h = next_h;
            let c = c_opt.context("prefill must initialize KV cache")?;
            let kb = c.k.repeat((k, 1, 1, 1))?.contiguous()?;
            let vb = c.v.repeat((k, 1, 1, 1))?.contiguous()?;
            caches.push(LayerKvCache { k: kb, v: vb });
        }
        let h_last = rms_norm_slow(&h.narrow(1, p_len - 1, 1)?, &self.norm_weight, self.cfg.rms_norm_eps as f32)?
            .reshape((1, self.cfg.hidden_size))?;
        let first_logits = h_last.matmul(&self.lm_head_t)?.to_dtype(DType::F32)?.flatten_all()?.to_vec1::<f32>()?;

        let mut outs: Vec<Vec<u32>> = vec![Vec::with_capacity(max_new_tokens); k];
        let mut finished = vec![false; k];
        let mut cur_tokens = vec![0u32; k];
        for i in 0..k {
            let tok = sample_token(&first_logits, temperature, top_p, rng);
            outs[i].push(tok);
            cur_tokens[i] = tok;
            if eos_ids.contains(&tok) {
                finished[i] = true;
            }
        }

        for step in 1..max_new_tokens {
            if finished.iter().all(|&f| f) {
                break;
            }
            let pos = p_len + step - 1;
            let step_ids = Tensor::from_slice(&cur_tokens, k, &self.device)?;
            let mut hs = self
                .embed_tokens
                .index_select(&step_ids, 0)?
                .reshape((k, 1, self.cfg.hidden_size))?
                .detach();
            let (cos_s, sin_s) = self.rotary.slice_at(pos, 1)?;
            for (layer, cache) in self.layers.iter().zip(caches.iter_mut()) {
                let (next_h, _) = layer_step_eval(layer, &hs, &cos_s, &sin_s, None, Some(cache))?;
                hs = next_h;
            }
            let hn = rms_norm_slow(&hs, &self.norm_weight, self.cfg.rms_norm_eps as f32)?
                .reshape((k, self.cfg.hidden_size))?;
            let logits_2d = hn.matmul(&self.lm_head_t)?.to_dtype(DType::F32)?.to_vec2::<f32>()?;
            for i in 0..k {
                if finished[i] {
                    continue;
                }
                let tok = sample_token(&logits_2d[i], temperature, top_p, rng);
                outs[i].push(tok);
                cur_tokens[i] = tok;
                if eos_ids.contains(&tok) {
                    finished[i] = true;
                }
            }
        }
        Ok(outs)
    }

    /// Expose single-step cached logits for exact unit-test parity against `forward_hidden`.
    pub fn eval_next_token_logits_cached(&self, prompt_ids: &[u32], cont_ids: &[u32]) -> Result<Vec<f32>> {
        let p_len = prompt_ids.len();
        let id_t = Tensor::from_slice(prompt_ids, p_len, &self.device)?;
        let mut h = self.embed_tokens.index_select(&id_t, 0)?.reshape((1, p_len, self.cfg.hidden_size))?.detach();
        let (cos, sin, mask) = self.rotary.slice(p_len)?;
        let mut caches = Vec::with_capacity(self.layers.len());
        for layer in &self.layers {
            let (nh, c) = layer_step_eval(layer, &h, &cos, &sin, Some(&mask), None)?;
            h = nh;
            caches.push(c.context("init cache")?);
        }
        for (idx, &tok) in cont_ids.iter().enumerate() {
            let t = Tensor::from_slice(&[tok], 1, &self.device)?;
            h = self.embed_tokens.index_select(&t, 0)?.reshape((1, 1, self.cfg.hidden_size))?.detach();
            let (cs, sn) = self.rotary.slice_at(p_len + idx, 1)?;
            for (layer, cache) in self.layers.iter().zip(caches.iter_mut()) {
                let (nh, _) = layer_step_eval(layer, &h, &cs, &sn, None, Some(cache))?;
                h = nh;
            }
        }
        let last = rms_norm_slow(&h.narrow(1, h.dim(1)? - 1, 1)?, &self.norm_weight, self.cfg.rms_norm_eps as f32)?
            .reshape((1, self.cfg.hidden_size))?;
        Ok(last.matmul(&self.lm_head_t)?.to_dtype(DType::F32)?.flatten_all()?.to_vec1::<f32>()?)
    }
}

fn sample_token(logits: &[f32], temperature: f64, top_p: f64, rng: &mut Rng64) -> u32 {
    if temperature <= 1e-5 {
        return logits
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i as u32)
            .unwrap_or(0);
    }
    let inv_t = 1.0 / (temperature as f32);
    let max_l = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut sum = 0.0f32;
    let mut probs: Vec<(u32, f32)> = Vec::with_capacity(64);
    for (i, &l) in logits.iter().enumerate() {
        let e = ((l - max_l) * inv_t).exp();
        sum += e;
        if e >= 1e-5 {
            probs.push((i as u32, e));
        }
    }
    if !sum.is_finite() || sum <= 0.0 || probs.is_empty() {
        return logits
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i as u32)
            .unwrap_or(0);
    }
    for p in &mut probs {
        p.1 /= sum;
    }
    if top_p < 0.9999 {
        probs.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut cum = 0.0f32;
        let mut keep = 0usize;
        for p in &probs {
            cum += p.1;
            keep += 1;
            if cum >= top_p as f32 {
                break;
            }
        }
        probs.truncate(keep.max(1));
        let renorm: f32 = probs.iter().map(|p| p.1).sum();
        for p in &mut probs {
            p.1 /= renorm;
        }
    }
    let u = ((rng.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
    let mut acc = 0.0f64;
    for &(id, p) in &probs {
        acc += p as f64;
        if u <= acc {
            return id;
        }
    }
    probs.last().map(|p| p.0).unwrap_or(0)
}
