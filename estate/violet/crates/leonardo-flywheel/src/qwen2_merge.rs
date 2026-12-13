//! Rotary embedding cache and zero-`unsafe` BF16 safetensors merge writer for `Qwen2Model`.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
#[cfg(feature = "cuda")]
use candle_core::CudaStorage;
use candle_core::backend::BackendStorage;
use candle_core::{CpuStorage, CustomOp1, D, DType, Device, Layout, Shape, Storage, Tensor};
use candle_nn::ops::rms_norm_slow;
use half::bf16;
use safetensors::{Dtype as StDtype, SafeTensors, serialize_to_file, tensor::TensorView};

use crate::lora::LoraLinear;
use crate::sys_metrics::sha256_file;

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
    pub(crate) fn forward(
        &self,
        x: &Tensor,
        cos: &Tensor,
        sin: &Tensor,
        mask_f32: Option<&Tensor>,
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
        let k = repeat_kv(
            &apply_rope(&k, cos, sin)?,
            self.num_heads / self.num_kv_heads,
        )?;
        let v = repeat_kv(&v, self.num_heads / self.num_kv_heads)?;
        let scores = (q.matmul(&k.t()?)? * (1.0 / (self.head_dim as f64).sqrt()))?;
        let probs = if let Some(mask) = mask_f32 {
            causal_softmax_fused(&scores, mask, v.dtype())?
        } else {
            candle_nn::ops::softmax_last_dim(&scores.to_dtype(DType::F32)?)?.to_dtype(v.dtype())?
        };
        let attn = probs
            .matmul(&v)?
            .transpose(1, 2)?
            .contiguous()?
            .reshape((b, seq, hidden))?;
        let x = (x + self.o_proj.forward(&attn)?)?;
        let h2 = rms_norm_slow(&x, &self.post_ln, self.eps)?;
        let mlp = self
            .down_proj
            .forward(&(self.gate_proj.forward(&h2)?.silu()? * self.up_proj.forward(&h2)?)?)?;
        Ok((x + mlp)?)
    }

    pub(crate) fn named_lora_projections(&self, layer_idx: usize) -> Vec<(String, &LoraLinear)> {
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

/// Fused-forward, analytic-backward causal softmax (`p * (g - sum(p * g))`),
/// cutting attention autograd VRAM by ~10x on long sequences (`seq <= 900`).
struct SoftmaxAnalyticBwd {
    probs: Tensor,
}

impl CustomOp1 for SoftmaxAnalyticBwd {
    fn name(&self) -> &'static str {
        "softmax_analytic_bwd"
    }

    fn cpu_fwd(&self, _s: &CpuStorage, _l: &Layout) -> candle_core::Result<(CpuStorage, Shape)> {
        let (st, l) = self.probs.storage_and_layout();
        match &*st {
            Storage::Cpu(c) => Ok((c.try_clone(l)?, l.shape().clone())),
            _ => candle_core::bail!("SoftmaxAnalyticBwd cpu_fwd expected CPU probs"),
        }
    }

    #[cfg(feature = "cuda")]
    fn cuda_fwd(&self, _s: &CudaStorage, _l: &Layout) -> candle_core::Result<(CudaStorage, Shape)> {
        let (st, l) = self.probs.storage_and_layout();
        match &*st {
            Storage::Cuda(c) => Ok((c.try_clone(l)?, l.shape().clone())),
            _ => candle_core::bail!("SoftmaxAnalyticBwd cuda_fwd expected CUDA probs"),
        }
    }

    fn bwd(
        &self,
        _arg: &Tensor,
        res: &Tensor,
        grad_res: &Tensor,
    ) -> candle_core::Result<Option<Tensor>> {
        let res_f = res.to_dtype(DType::F32)?;
        let g_f = grad_res.to_dtype(DType::F32)?;
        let dot = (&res_f * &g_f)?.sum_keepdim(D::Minus1)?;
        let gx = (&res_f * g_f.broadcast_sub(&dot)?)?.to_dtype(grad_res.dtype())?;
        Ok(Some(gx))
    }
}

pub fn attention_mask_f32(seq: usize, causal: bool, device: &Device) -> Result<Tensor> {
    let mut mask_v = vec![0.0f32; seq * seq];
    if causal {
        for r in 0..seq {
            for c in (r + 1)..seq {
                mask_v[r * seq + c] = -1e9f32;
            }
        }
    }
    Ok(Tensor::from_vec(mask_v, (1, 1, seq, seq), device)?)
}

pub(crate) fn causal_softmax_fused(
    scores: &Tensor,
    mask_f32: &Tensor,
    out_dtype: DType,
) -> Result<Tensor> {
    let masked_f32 = scores
        .detach()
        .to_dtype(DType::F32)?
        .broadcast_add(mask_f32)?;
    let probs_det = candle_nn::ops::softmax_last_dim(&masked_f32)?
        .to_dtype(out_dtype)?
        .contiguous()?
        .detach();
    Ok(scores.apply_op1(SoftmaxAnalyticBwd { probs: probs_det })?)
}

pub(crate) struct RotaryCache {
    cos: Tensor, // [1, 1, max_seq, head_dim]
    sin: Tensor, // [1, 1, max_seq, head_dim]
}

impl RotaryCache {
    pub(crate) fn new(
        head_dim: usize,
        max_seq: usize,
        theta: f64,
        dtype: DType,
        device: &Device,
    ) -> Result<Self> {
        let half = head_dim / 2;
        let inv_freq: Vec<f64> = (0..half)
            .map(|i| 1.0 / theta.powf((2 * i) as f64 / (head_dim as f64)))
            .collect();
        let mut cos_v = Vec::with_capacity(max_seq * head_dim);
        let mut sin_v = Vec::with_capacity(max_seq * head_dim);
        for pos in 0..max_seq {
            let mut row_c = Vec::with_capacity(half);
            let mut row_s = Vec::with_capacity(half);
            for &f in &inv_freq {
                let ang = (pos as f64) * f;
                row_c.push(ang.cos() as f32);
                row_s.push(ang.sin() as f32);
            }
            cos_v.extend_from_slice(&row_c);
            cos_v.extend_from_slice(&row_c);
            sin_v.extend_from_slice(&row_s);
            sin_v.extend_from_slice(&row_s);
        }
        let cos = Tensor::from_vec(cos_v, (1, 1, max_seq, head_dim), device)?.to_dtype(dtype)?;
        let sin = Tensor::from_vec(sin_v, (1, 1, max_seq, head_dim), device)?.to_dtype(dtype)?;
        Ok(Self { cos, sin })
    }

    pub(crate) fn slice(&self, seq: usize) -> Result<(Tensor, Tensor)> {
        Ok((self.cos.narrow(2, 0, seq)?, self.sin.narrow(2, 0, seq)?))
    }
}

pub(crate) fn apply_rope(x: &Tensor, cos: &Tensor, sin: &Tensor) -> Result<Tensor> {
    let hd = x.dim(D::Minus1)?;
    let half = hd / 2;
    let x1 = x.narrow(D::Minus1, 0, half)?;
    let x2 = x.narrow(D::Minus1, half, half)?;
    let rot = Tensor::cat(&[&x2.neg()?, &x1], D::Minus1)?;
    Ok((x.broadcast_mul(cos)? + rot.broadcast_mul(sin)?)?)
}

pub(crate) fn repeat_kv(x: &Tensor, n_rep: usize) -> Result<Tensor> {
    if n_rep == 1 {
        return Ok(x.clone());
    }
    let (b, kv_h, seq, hd) = x.dims4()?;
    Ok(x.unsqueeze(2)?
        .expand((b, kv_h, n_rep, seq, hd))?
        .contiguous()?
        .reshape((b, kv_h * n_rep, seq, hd))?)
}

pub(crate) fn write_merged_safetensors(
    named_projs: Vec<(String, &LoraLinear)>,
    orig_st_path: &Path,
    out_st_path: &Path,
) -> Result<(usize, u64, String, usize)> {
    let mut merged_map: BTreeMap<String, (Vec<usize>, Vec<u8>)> = BTreeMap::new();
    let mut merged_count = 0usize;
    for (name, proj) in named_projs {
        if proj.lora.is_some() {
            let w_cpu = proj
                .merged_weight()?
                .to_device(&Device::Cpu)?
                .to_dtype(DType::BF16)?
                .contiguous()?;
            let shape = w_cpu.dims().to_vec();
            let vals = w_cpu.flatten_all()?.to_vec1::<bf16>()?;
            let mut bytes = Vec::with_capacity(vals.len() * 2);
            for v in vals {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            merged_map.insert(name, (shape, bytes));
            merged_count += 1;
        }
    }
    let orig_bytes =
        fs::read(orig_st_path).with_context(|| format!("reading {}", orig_st_path.display()))?;
    let orig_st =
        SafeTensors::deserialize(&orig_bytes).context("deserializing original safetensors")?;
    let mut views: Vec<(String, TensorView<'_>)> = Vec::new();
    for name in orig_st.names() {
        if let Some((shape, bytes)) = merged_map.get(name) {
            let tv = TensorView::new(StDtype::BF16, shape.clone(), bytes)
                .map_err(|e| anyhow::anyhow!("creating merged TensorView for {name}: {e}"))?;
            views.push((name.to_string(), tv));
        } else {
            let tv = orig_st
                .tensor(name)
                .map_err(|e| anyhow::anyhow!("reading original TensorView {name}: {e}"))?;
            views.push((name.to_string(), tv));
        }
    }
    let tensor_count = views.len();
    let mut meta = HashMap::new();
    meta.insert("format".to_string(), "pt".to_string());
    if let Some(parent) = out_st_path.parent() {
        fs::create_dir_all(parent)?;
    }
    serialize_to_file(views, Some(meta), out_st_path)
        .map_err(|e| anyhow::anyhow!("writing merged safetensors: {e}"))?;
    let file_bytes = fs::metadata(out_st_path)?.len();
    let sha = sha256_file(out_st_path)?;
    Ok((tensor_count, file_bytes, sha, merged_count))
}
