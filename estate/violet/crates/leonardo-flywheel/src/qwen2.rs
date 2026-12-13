//! Pure-Rust Candle Qwen2 transformer with frozen BF16 base weights, detached bottom layers,
//! F32 LoRA adapters on top layers, and tied `lm_head`.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use candle_core::{D, DType, Device, Tensor, Var};
use candle_nn::ops::rms_norm_slow;
use serde::{Deserialize, Serialize};

use crate::lora::{FrozenMatmul, LoraLinear};
use crate::qwen2_merge::{Qwen2Layer, RotaryCache, attention_mask_f32, write_merged_safetensors};
use crate::sys_metrics::Rng64;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Qwen2Config {
    pub vocab_size: usize,
    pub hidden_size: usize,
    pub intermediate_size: usize,
    pub num_hidden_layers: usize,
    pub num_attention_heads: usize,
    pub num_key_value_heads: usize,
    pub rms_norm_eps: f64,
    pub rope_theta: f64,
    #[serde(default = "default_true")]
    pub tie_word_embeddings: bool,
}

fn default_true() -> bool {
    true
}

impl Qwen2Config {
    pub fn head_dim(&self) -> usize {
        self.hidden_size / self.num_attention_heads
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LoraLoadSpec {
    pub lora_start_layer: usize,
    pub lora_r: usize,
    pub lora_alpha: f64,
    pub max_seq: usize,
    pub dtype: DType,
}

pub struct Qwen2Model {
    pub cfg: Qwen2Config,
    pub lora_start_layer: usize,
    pub device: Device,
    embed_tokens: Tensor,
    lm_head_t: Tensor,
    norm_weight: Tensor,
    layers: Vec<Qwen2Layer>,
    rotary: RotaryCache,
}

impl Qwen2Model {
    pub fn from_tensors(
        cfg: Qwen2Config,
        mut tensors: HashMap<String, Tensor>,
        spec: LoraLoadSpec,
        device: &Device,
        rng: &mut Rng64,
    ) -> Result<Self> {
        let opt_lm = tensors.remove("lm_head.weight");
        let mut take = |name: &str| -> Result<Tensor> {
            let t = tensors
                .remove(name)
                .with_context(|| format!("missing tensor '{name}'"))?;
            Ok(t.to_device(device)?.to_dtype(spec.dtype)?.detach())
        };

        let embed_tokens = take("model.embed_tokens.weight")?;
        let lm_head_t = if let Some(lm) = opt_lm {
            lm.to_device(device)?.to_dtype(spec.dtype)?.detach().t()?
        } else {
            // Zero-copy tied transpose view of embed_tokens (saves 260 MiB VRAM!).
            embed_tokens.t()?
        };
        let norm_weight = take("model.norm.weight")?;

        let mut layers = Vec::with_capacity(cfg.num_hidden_layers);
        for i in 0..cfg.num_hidden_layers {
            let p = format!("model.layers.{i}");
            let attach = i >= spec.lora_start_layer;
            let input_ln = take(&format!("{p}.input_layernorm.weight"))?;
            let post_ln = take(&format!("{p}.post_attention_layernorm.weight"))?;
            let q_proj = LoraLinear::new(
                take(&format!("{p}.self_attn.q_proj.weight"))?,
                Some(take(&format!("{p}.self_attn.q_proj.bias"))?),
                attach,
                spec.lora_r,
                spec.lora_alpha,
                rng,
            )?;
            let k_proj = LoraLinear::new(
                take(&format!("{p}.self_attn.k_proj.weight"))?,
                Some(take(&format!("{p}.self_attn.k_proj.bias"))?),
                attach,
                spec.lora_r,
                spec.lora_alpha,
                rng,
            )?;
            let v_proj = LoraLinear::new(
                take(&format!("{p}.self_attn.v_proj.weight"))?,
                Some(take(&format!("{p}.self_attn.v_proj.bias"))?),
                attach,
                spec.lora_r,
                spec.lora_alpha,
                rng,
            )?;
            let o_proj = LoraLinear::new(
                take(&format!("{p}.self_attn.o_proj.weight"))?,
                None,
                attach,
                spec.lora_r,
                spec.lora_alpha,
                rng,
            )?;
            let gate_proj = LoraLinear::new(
                take(&format!("{p}.mlp.gate_proj.weight"))?,
                None,
                attach,
                spec.lora_r,
                spec.lora_alpha,
                rng,
            )?;
            let up_proj = LoraLinear::new(
                take(&format!("{p}.mlp.up_proj.weight"))?,
                None,
                attach,
                spec.lora_r,
                spec.lora_alpha,
                rng,
            )?;
            let down_proj = LoraLinear::new(
                take(&format!("{p}.mlp.down_proj.weight"))?,
                None,
                attach,
                spec.lora_r,
                spec.lora_alpha,
                rng,
            )?;
            layers.push(Qwen2Layer {
                input_ln,
                post_ln,
                q_proj,
                k_proj,
                v_proj,
                o_proj,
                gate_proj,
                up_proj,
                down_proj,
                num_heads: cfg.num_attention_heads,
                num_kv_heads: cfg.num_key_value_heads,
                head_dim: cfg.head_dim(),
                eps: cfg.rms_norm_eps as f32,
            });
        }
        let rotary = RotaryCache::new(
            cfg.head_dim(),
            spec.max_seq,
            cfg.rope_theta,
            spec.dtype,
            device,
        )?;
        Ok(Self {
            cfg,
            lora_start_layer: spec.lora_start_layer,
            device: device.clone(),
            embed_tokens,
            lm_head_t,
            norm_weight,
            layers,
            rotary,
        })
    }

    pub fn load_safetensors(
        model_dir: &Path,
        spec: LoraLoadSpec,
        device: &Device,
        rng: &mut Rng64,
    ) -> Result<Self> {
        let cfg: Qwen2Config = serde_json::from_str(
            &fs::read_to_string(model_dir.join("config.json")).context("reading config.json")?,
        )?;
        let st_path = model_dir.join("model.safetensors");
        // Load onto CPU first so tensors stream to CUDA one-by-one with zero duplicate VRAM peak!
        let tensors = candle_core::safetensors::load(&st_path, &Device::Cpu)
            .with_context(|| format!("loading {}", st_path.display()))?;
        Self::from_tensors(cfg, tensors, spec, device, rng)
    }

    pub fn trainable_vars(&self) -> Vec<Var> {
        let mut vars = Vec::new();
        for (i, layer) in self.layers.iter().enumerate() {
            for (_, proj) in layer.named_lora_projections(i) {
                proj.push_trainable_vars(&mut vars);
            }
        }
        vars
    }

    pub fn forward_hidden(&self, ids: &[u32]) -> Result<Tensor> {
        self.forward_hidden_mode(ids, true)
    }

    pub fn forward_hidden_mode(&self, ids: &[u32], causal: bool) -> Result<Tensor> {
        let seq = ids.len();
        let id_t = Tensor::from_slice(ids, seq, &self.device)?;
        let mut h =
            self.embed_tokens
                .index_select(&id_t, 0)?
                .reshape((1, seq, self.cfg.hidden_size))?;
        let (cos, sin) = self.rotary.slice(seq)?;
        let mask = if causal {
            Some(attention_mask_f32(seq, true, &self.device)?)
        } else {
            None
        };
        for (idx, layer) in self.layers.iter().enumerate() {
            if idx == self.lora_start_layer && self.lora_start_layer > 0 {
                h = h.detach();
                self.device.synchronize()?;
            }
            h = layer
                .forward(&h, &cos, &sin, mask.as_ref())
                .with_context(|| format!("forward layer {idx} (seq={seq})"))?;
        }
        Ok(rms_norm_slow(
            &h,
            &self.norm_weight,
            self.cfg.rms_norm_eps as f32,
        )?)
    }

    pub fn lm_head_logits(&self, hidden_2d: &Tensor) -> Result<Tensor> {
        Ok(hidden_2d.matmul(&self.lm_head_t)?.to_dtype(DType::F32)?)
    }

    pub fn sequence_mean_logprob(&self, ids: &[u32], resp_start: usize) -> Result<Tensor> {
        if resp_start == 0 || resp_start >= ids.len() {
            bail!("invalid resp_start {resp_start} for seq len {}", ids.len());
        }
        let resp_len = ids.len() - resp_start;
        let h = self.forward_hidden(ids)?;
        let h_slice = h
            .narrow(1, resp_start - 1, resp_len)?
            .reshape((resp_len, self.cfg.hidden_size))?;
        let logits = FrozenMatmul::apply(&h_slice, &self.lm_head_t)?.to_dtype(DType::F32)?;
        let targets = Tensor::from_slice(&ids[resp_start..], resp_len, &self.device)?;
        Ok(candle_nn::loss::cross_entropy(&logits, &targets)?.neg()?)
    }

    /// Memory-bounded chunked cross-entropy: computes exact scalar `mean_logprob` and exact
    /// autograd `GradStore` without materializing `[resp_len, vocab]` inside Candle's graph.
    pub fn sequence_mean_logprob_and_grads(
        &self,
        ids: &[u32],
        resp_start: usize,
        chunk_tokens: usize,
    ) -> Result<(f64, candle_core::backprop::GradStore)> {
        if resp_start == 0 || resp_start >= ids.len() {
            bail!("invalid resp_start {resp_start} for seq len {}", ids.len());
        }
        let resp_len = ids.len() - resp_start;
        let h = self.forward_hidden(ids)?;
        let h_slice = h
            .narrow(1, resp_start - 1, resp_len)?
            .reshape((resp_len, self.cfg.hidden_size))?;
        let h_det = h_slice.detach();
        let lm_t_t = self.lm_head_t.t()?;
        let scale = 1.0 / (resp_len as f64);
        let step = chunk_tokens.max(1);

        let mut lp_sum = 0.0f64;
        let mut grad_chunks: Vec<Tensor> = Vec::with_capacity(resp_len.div_ceil(step));
        let mut offset = 0usize;
        while offset < resp_len {
            let c = (resp_len - offset).min(step);
            let hc = h_det.narrow(0, offset, c)?;
            let logits = hc.matmul(&self.lm_head_t)?.to_dtype(DType::F32)?;
            let log_p = candle_nn::ops::log_softmax(&logits, D::Minus1)?;
            let tgt = Tensor::from_slice(
                &ids[resp_start + offset..resp_start + offset + c],
                (c, 1),
                &self.device,
            )?;
            lp_sum += log_p.gather(&tgt, 1)?.sum_all()?.to_scalar::<f32>()? as f64;
            let ones = Tensor::ones((c, 1), DType::F32, &self.device)?;
            let g_z = (log_p.exp()?.neg()?.scatter_add(&tgt, &ones, 1)? * scale)?;
            let g_h = g_z.to_dtype(hc.dtype())?.matmul(&lm_t_t)?.detach();
            grad_chunks.push(g_h);
            offset += c;
        }
        let grad_h = Tensor::cat(&grad_chunks, 0)?.detach();
        let surrogate = (h_slice * grad_h)?.sum_all()?;
        let grads = surrogate
            .backward()
            .with_context(|| format!("surrogate backward (seq={}, resp={resp_len})", ids.len()))?;
        Ok((lp_sum * scale, grads))
    }

    pub fn save_merged_safetensors(
        &self,
        orig_st_path: &Path,
        out_st_path: &Path,
    ) -> Result<(usize, u64, String, usize)> {
        let mut projs = Vec::new();
        for (i, layer) in self.layers.iter().enumerate() {
            projs.extend(layer.named_lora_projections(i));
        }
        write_merged_safetensors(projs, orig_st_path, out_st_path)
    }
}
