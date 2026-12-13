//! Generalized Pure-Rust Candle Qwen2 transformer (`0.5B` 24-layer, `1.5B` 28-layer, etc.)
//! with frozen BF16 base weights, configurable full-depth or top-K F32 LoRA, tied/untied `lm_head`,
//! cached causal mask + RoPE, and memory-bounded chunked analytical cross-entropy.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use candle_core::{D, DType, Device, Tensor, Var};
use candle_nn::ops::rms_norm_slow;
use serde::{Deserialize, Serialize};

use crate::data::Rng64;
use crate::lora::{FrozenMatmul, LoraLinear};
use crate::qwen2_merge::{
    RotaryCache, apply_rope, causal_softmax_fused, repeat_kv, write_merged_safetensors_shards,
};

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

pub(crate) struct Qwen2Layer {
    pub(crate) input_ln: Tensor,
    pub(crate) post_ln: Tensor,
    pub(crate) q_proj: LoraLinear,
    pub(crate) k_proj: LoraLinear,
    pub(crate) v_proj: LoraLinear,
    pub(crate) o_proj: LoraLinear,
    pub(crate) gate_proj: LoraLinear,
    pub(crate) up_proj: LoraLinear,
    pub(crate) down_proj: LoraLinear,
    pub(crate) num_heads: usize,
    pub(crate) num_kv_heads: usize,
    pub(crate) head_dim: usize,
    pub(crate) eps: f32,
}

impl Qwen2Layer {
    fn forward(
        &self,
        x: &Tensor,
        cos: &Tensor,
        sin: &Tensor,
        mask_f32: &Tensor,
    ) -> Result<Tensor> {
        let (b, seq, hidden) = x.dims3()?;
        let h = rms_norm_slow(x, &self.input_ln, self.eps)?;
        let q = self
            .q_proj
            .forward(&h)?
            .reshape((b, seq, self.num_heads, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;
        let k = self
            .k_proj
            .forward(&h)?
            .reshape((b, seq, self.num_kv_heads, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;
        let v = self
            .v_proj
            .forward(&h)?
            .reshape((b, seq, self.num_kv_heads, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;

        let q = apply_rope(&q, cos, sin)?;
        let k = apply_rope(&k, cos, sin)?;
        let n_rep = self.num_heads / self.num_kv_heads;
        let k = repeat_kv(&k, n_rep)?;
        let v = repeat_kv(&v, n_rep)?;

        let scale = 1.0 / (self.head_dim as f64).sqrt();
        let scores = (q.matmul(&k.t()?)? * scale)?;
        let probs = causal_softmax_fused(&scores, mask_f32, v.dtype())?;
        let attn = probs
            .matmul(&v)?
            .transpose(1, 2)?
            .contiguous()?
            .reshape((b, seq, hidden))?;
        let x = (x + self.o_proj.forward(&attn)?)?;

        let h2 = rms_norm_slow(&x, &self.post_ln, self.eps)?;
        let gate = self.gate_proj.forward(&h2)?.silu()?;
        let up = self.up_proj.forward(&h2)?;
        let mlp = self.down_proj.forward(&(gate * up)?)?;
        Ok((x + mlp)?)
    }

    fn named_lora_projections(&self, layer_idx: usize) -> Vec<(String, &LoraLinear)> {
        let p = format!("model.layers.{layer_idx}");
        vec![
            (format!("{p}.self_attn.q_proj.weight"), &self.q_proj),
            (format!("{p}.self_attn.k_proj.weight"), &self.k_proj),
            (format!("{p}.self_attn.v_proj.weight"), &self.v_proj),
            (format!("{p}.self_attn.o_proj.weight"), &self.o_proj),
            (format!("{p}.mlp.gate_proj.weight"), &self.gate_proj),
            (format!("{p}.mlp.up_proj.weight"), &self.up_proj),
            (format!("{p}.mlp.down_proj.weight"), &self.down_proj),
        ]
    }
}

pub struct Qwen2Model {
    pub cfg: Qwen2Config,
    pub lora_start_layer: usize,
    pub device: Device,
    pub(crate) embed_tokens: Tensor,
    pub(crate) lm_head_w: Tensor,
    pub(crate) lm_head_t: Tensor,
    pub(crate) norm_weight: Tensor,
    pub(crate) layers: Vec<Qwen2Layer>,
    pub(crate) rotary: RotaryCache,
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
        let lm_head_w = if let Some(lm) = opt_lm {
            lm.to_device(device)?.to_dtype(spec.dtype)?.detach()
        } else {
            embed_tokens.clone()
        };
        let lm_head_t = lm_head_w.t()?;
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
                attach, spec.lora_r, spec.lora_alpha, rng,
            )?;
            let k_proj = LoraLinear::new(
                take(&format!("{p}.self_attn.k_proj.weight"))?,
                Some(take(&format!("{p}.self_attn.k_proj.bias"))?),
                attach, spec.lora_r, spec.lora_alpha, rng,
            )?;
            let v_proj = LoraLinear::new(
                take(&format!("{p}.self_attn.v_proj.weight"))?,
                Some(take(&format!("{p}.self_attn.v_proj.bias"))?),
                attach, spec.lora_r, spec.lora_alpha, rng,
            )?;
            let o_proj = LoraLinear::new(
                take(&format!("{p}.self_attn.o_proj.weight"))?,
                None, attach, spec.lora_r, spec.lora_alpha, rng,
            )?;
            let gate_proj = LoraLinear::new(
                take(&format!("{p}.mlp.gate_proj.weight"))?,
                None, attach, spec.lora_r, spec.lora_alpha, rng,
            )?;
            let up_proj = LoraLinear::new(
                take(&format!("{p}.mlp.up_proj.weight"))?,
                None, attach, spec.lora_r, spec.lora_alpha, rng,
            )?;
            let down_proj = LoraLinear::new(
                take(&format!("{p}.mlp.down_proj.weight"))?,
                None, attach, spec.lora_r, spec.lora_alpha, rng,
            )?;
            layers.push(Qwen2Layer {
                input_ln, post_ln, q_proj, k_proj, v_proj, o_proj, gate_proj, up_proj, down_proj,
                num_heads: cfg.num_attention_heads,
                num_kv_heads: cfg.num_key_value_heads,
                head_dim: cfg.head_dim(),
                eps: cfg.rms_norm_eps as f32,
            });
        }
        let rotary = RotaryCache::new(cfg.head_dim(), spec.max_seq, cfg.rope_theta, spec.dtype, device)?;
        Ok(Self {
            cfg, lora_start_layer: spec.lora_start_layer, device: device.clone(),
            embed_tokens, lm_head_w, lm_head_t, norm_weight, layers, rotary,
        })
    }

    pub fn load_safetensors_shards(
        config_path: &Path,
        shard_paths: &[PathBuf],
        spec: LoraLoadSpec,
        device: &Device,
        rng: &mut Rng64,
    ) -> Result<Self> {
        let cfg: Qwen2Config = serde_json::from_str(
            &fs::read_to_string(config_path)
                .with_context(|| format!("reading {}", config_path.display()))?,
        )?;
        let mut tensors: HashMap<String, Tensor> = HashMap::new();
        for sp in shard_paths {
            let shard = candle_core::safetensors::load(sp, &Device::Cpu)
                .with_context(|| format!("loading shard {}", sp.display()))?;
            tensors.extend(shard);
        }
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
        let seq = ids.len();
        let id_t = Tensor::from_slice(ids, seq, &self.device)?;
        let mut h = self
            .embed_tokens
            .index_select(&id_t, 0)?
            .reshape((1, seq, self.cfg.hidden_size))?;
        let (cos, sin, mask) = self.rotary.slice(seq)?;
        for (idx, layer) in self.layers.iter().enumerate() {
            if idx == self.lora_start_layer && self.lora_start_layer > 0 {
                h = h.detach();
            }
            h = layer
                .forward(&h, &cos, &sin, &mask)
                .with_context(|| format!("forward layer {idx} (seq={seq})"))?;
        }
        Ok(rms_norm_slow(&h, &self.norm_weight, self.cfg.rms_norm_eps as f32)?)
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
            let tgt = Tensor::from_slice(&ids[resp_start + offset..resp_start + offset + c], (c, 1), &self.device)?;
            lp_sum += log_p.gather(&tgt, 1)?.sum_all()?.to_scalar::<f32>()? as f64;
            let ones = Tensor::ones((c, 1), DType::F32, &self.device)?;
            let g_z = (log_p.exp()?.neg()?.scatter_add(&tgt, &ones, 1)? * scale)?;
            let g_h = g_z.to_dtype(hc.dtype())?.matmul(&self.lm_head_w)?.detach();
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
        orig_shards: &[PathBuf],
        out_st_path: &Path,
    ) -> Result<(usize, u64, String, usize)> {
        let mut projs = Vec::new();
        for (i, layer) in self.layers.iter().enumerate() {
            projs.extend(layer.named_lora_projections(i));
        }
        write_merged_safetensors_shards(projs, orig_shards, out_st_path)
    }
}
