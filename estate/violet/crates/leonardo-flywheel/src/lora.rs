//! Pure-Rust Candle F32 LoRA adapter over frozen BF16/F32 linear weights (with zero-rhs-grad
//! `CustomOp1` frozen matmul) and gradient-accumulating clipped AdamW optimizer.

use candle_core::backend::BackendStorage;
use candle_core::{
    CpuStorage, CustomOp1, DType, Device, Layout, Result, Shape, Storage, Tensor, Var,
    backprop::GradStore,
};

#[cfg(feature = "cuda")]
use candle_core::CudaStorage;

use crate::sys_metrics::Rng64;

/// Zero-rhs-grad matmul against a frozen detached 2D weight view `weight_t: [in_f, out_f]`.
/// Avoids Candle 0.11's unconditional `rhs_grad` + `zeros_like` allocation on frozen weights.
pub struct FrozenMatmul {
    pub weight_t: Tensor,
}

impl FrozenMatmul {
    pub fn apply(x2: &Tensor, weight_t: &Tensor) -> Result<Tensor> {
        x2.contiguous()?.apply_op1(Self {
            weight_t: weight_t.clone(),
        })
    }
}

impl CustomOp1 for FrozenMatmul {
    fn name(&self) -> &'static str {
        "frozen_matmul"
    }

    fn cpu_fwd(&self, s: &CpuStorage, l: &Layout) -> Result<(CpuStorage, Shape)> {
        let (m, k) = l.shape().dims2()?;
        let (k2, n) = self.weight_t.dims2()?;
        if k != k2 {
            candle_core::bail!("FrozenMatmul shape mismatch: ({m},{k}) x ({k2},{n})");
        }
        let (rhs_s, rhs_l) = self.weight_t.storage_and_layout();
        match &*rhs_s {
            Storage::Cpu(rhs) => Ok((s.matmul(rhs, (1, m, n, k), l, rhs_l)?, Shape::from((m, n)))),
            _ => candle_core::bail!("FrozenMatmul cpu_fwd expected CPU weight"),
        }
    }

    #[cfg(feature = "cuda")]
    fn cuda_fwd(&self, s: &CudaStorage, l: &Layout) -> Result<(CudaStorage, Shape)> {
        let (m, k) = l.shape().dims2()?;
        let (k2, n) = self.weight_t.dims2()?;
        if k != k2 {
            candle_core::bail!("FrozenMatmul shape mismatch: ({m},{k}) x ({k2},{n})");
        }
        let (rhs_s, rhs_l) = self.weight_t.storage_and_layout();
        match &*rhs_s {
            Storage::Cuda(rhs) => Ok((s.matmul(rhs, (1, m, n, k), l, rhs_l)?, Shape::from((m, n)))),
            _ => candle_core::bail!("FrozenMatmul cuda_fwd expected CUDA weight"),
        }
    }

    fn bwd(&self, _arg: &Tensor, _res: &Tensor, grad_res: &Tensor) -> Result<Option<Tensor>> {
        // Compute ONLY grad_lhs = grad_res @ weight_t.t(); zero frozen rhs_grad allocated!
        Ok(Some(grad_res.matmul(&self.weight_t.t()?)?))
    }
}

#[derive(Clone)]
pub struct LoraAdapter {
    pub a: Var, // [r, in_features], F32
    pub b: Var, // [out_features, r], F32
    pub scale: f64,
}

#[derive(Clone)]
pub struct LoraLinear {
    pub w_t: Tensor,          // [in_features, out_features], zero-copy transposed frozen view
    pub bias: Option<Tensor>, // [out_features], frozen
    pub in_features: usize,
    pub out_features: usize,
    pub lora: Option<LoraAdapter>,
}

impl LoraLinear {
    pub fn new(
        weight: Tensor,
        bias: Option<Tensor>,
        attach_lora: bool,
        r: usize,
        alpha: f64,
        rng: &mut Rng64,
    ) -> Result<Self> {
        let (out_features, in_features) = weight.dims2()?;
        let device = weight.device().clone();
        // Zero-copy strided transpose view (no duplicate weight allocation in VRAM!).
        let w_t = weight.detach().t()?;
        let bias = bias.map(|b| b.detach());

        let lora = if attach_lora {
            let bound = (1.0f32 / (in_features as f32).sqrt()).min(0.1);
            let mut a_data = Vec::with_capacity(r * in_features);
            for _ in 0..(r * in_features) {
                a_data.push(rng.next_f32_uniform(bound));
            }
            let a_t = Tensor::from_vec(a_data, (r, in_features), &device)?;
            let b_t = Tensor::zeros((out_features, r), DType::F32, &device)?;
            Some(LoraAdapter {
                a: Var::from_tensor(&a_t)?,
                b: Var::from_tensor(&b_t)?,
                scale: alpha / (r as f64),
            })
        } else {
            None
        };

        Ok(Self {
            w_t,
            bias,
            in_features,
            out_features,
            lora,
        })
    }

    pub fn forward(&self, x: &Tensor) -> Result<Tensor> {
        let dims = x.dims();
        let last = *dims.last().unwrap_or(&0);
        let batch_rows: usize = dims[..dims.len() - 1].iter().product();
        let x2 = x.reshape((batch_rows, last))?;
        let mut out = FrozenMatmul::apply(&x2, &self.w_t)?;
        if let Some(bias) = &self.bias {
            out = out.broadcast_add(bias)?;
        }
        if let Some(lora) = &self.lora {
            let out_dt = out.dtype();
            // Cast small LoRA matrices (r x in, out x r) to activation dtype and scale in rank-r space
            // so [seq, intermediate] activations stay half-precision (~4x lower backward VRAM!).
            let a_t = lora.a.as_tensor().to_dtype(out_dt)?.t()?;
            let b_t = lora.b.as_tensor().to_dtype(out_dt)?.t()?;
            let low_rank = (x2.matmul(&a_t)? * lora.scale)?;
            let delta = low_rank.matmul(&b_t)?;
            out = (out + delta)?;
        }
        let mut out_dims = dims[..dims.len() - 1].to_vec();
        out_dims.push(self.out_features);
        out.reshape(out_dims)
    }

    pub fn push_trainable_vars(&self, vars: &mut Vec<Var>) {
        if let Some(lora) = &self.lora {
            vars.push(lora.a.clone());
            vars.push(lora.b.clone());
        }
    }

    /// Return merged weight `[out_features, in_features]` in the original base weight dtype.
    pub fn merged_weight(&self) -> Result<Tensor> {
        let base_w = self.w_t.t()?.contiguous()?;
        let Some(lora) = &self.lora else {
            return Ok(base_w);
        };
        let delta = (lora.b.as_tensor().matmul(lora.a.as_tensor())? * lora.scale)?;
        let merged_f32 = (base_w.to_dtype(DType::F32)? + delta)?;
        merged_f32.to_dtype(base_w.dtype())
    }
}

/// Gradient-accumulating AdamW over F32 LoRA `Var`s with global L2 norm clipping.
/// Uses pre-allocated persistent `Var` buffers (`m`, `v`, `accum`) updated in-place via `Var::set`
/// so ZERO long-lived CUDA allocations occur during the training loop (preventing pool fragmentation).
pub struct LoraAdamW {
    vars: Vec<Var>,
    m: Vec<Var>,
    v: Vec<Var>,
    accum: Vec<Var>,
    has_grad: Vec<bool>,
    step_t: u64,
    beta1: f64,
    beta2: f64,
    eps: f64,
    weight_decay: f64,
    max_grad_norm: f64,
}

impl LoraAdamW {
    pub fn new(vars: Vec<Var>, weight_decay: f64, max_grad_norm: f64) -> Result<Self> {
        let mut m = Vec::with_capacity(vars.len());
        let mut v = Vec::with_capacity(vars.len());
        let mut accum = Vec::with_capacity(vars.len());
        for var in &vars {
            m.push(Var::zeros(var.shape(), DType::F32, var.device())?);
            v.push(Var::zeros(var.shape(), DType::F32, var.device())?);
            accum.push(Var::zeros(var.shape(), DType::F32, var.device())?);
        }
        let has_grad = vec![false; vars.len()];
        Ok(Self {
            vars,
            m,
            v,
            accum,
            has_grad,
            step_t: 0,
            beta1: 0.9,
            beta2: 0.999,
            eps: 1e-8,
            weight_decay,
            max_grad_norm,
        })
    }

    pub fn trainable_param_count(&self) -> usize {
        self.vars.iter().map(|v| v.elem_count()).sum()
    }

    /// Extract ONLY the trainable LoRA gradients so the caller can immediately drop `GradStore`.
    pub fn extract_var_grads(&self, grads: &GradStore) -> Result<Vec<Option<Tensor>>> {
        let mut out = Vec::with_capacity(self.vars.len());
        for var in &self.vars {
            if let Some(g) = grads.get(var) {
                out.push(Some(g.detach().to_dtype(DType::F32)?));
            } else {
                out.push(None);
            }
        }
        Ok(out)
    }

    pub fn accumulate_extracted(&mut self, extracted: &[Option<Tensor>], scale: f64) -> Result<()> {
        for (i, g_opt) in extracted.iter().enumerate() {
            if let Some(g) = g_opt {
                let g_scaled = (g * scale)?;
                if self.has_grad[i] {
                    let sum = (self.accum[i].as_tensor() + &g_scaled)?.detach();
                    self.accum[i].set(&sum)?;
                } else {
                    self.accum[i].set(&g_scaled.detach())?;
                    self.has_grad[i] = true;
                }
            }
        }
        Ok(())
    }

    pub fn accumulate(&mut self, grads: &GradStore, scale: f64) -> Result<()> {
        let ex = self.extract_var_grads(grads)?;
        self.accumulate_extracted(&ex, scale)
    }

    pub fn step(&mut self, lr: f64) -> Result<f64> {
        self.step_t += 1;
        let mut norm_sq = 0.0f64;
        for (i, &active) in self.has_grad.iter().enumerate() {
            if active {
                let s = self.accum[i].as_tensor().sqr()?.sum_all()?.to_scalar::<f32>()? as f64;
                norm_sq += s;
            }
        }
        let grad_norm = norm_sq.sqrt();
        let clip_scale = if grad_norm > self.max_grad_norm && grad_norm > 0.0 {
            self.max_grad_norm / grad_norm
        } else {
            1.0
        };

        let scale_m = 1.0 / (1.0 - self.beta1.powi(self.step_t as i32));
        let scale_v = 1.0 / (1.0 - self.beta2.powi(self.step_t as i32));
        let wd_factor = 1.0 - lr * self.weight_decay;

        for i in 0..self.vars.len() {
            if !self.has_grad[i] {
                continue;
            }
            self.has_grad[i] = false;
            let g_raw = self.accum[i].as_tensor().detach();
            let g = if clip_scale < 1.0 {
                (g_raw * clip_scale)?
            } else {
                g_raw
            };
            let next_m =
                ((self.m[i].as_tensor() * self.beta1)? + (&g * (1.0 - self.beta1))?)?.detach();
            let next_v =
                ((self.v[i].as_tensor() * self.beta2)? + (g.sqr()? * (1.0 - self.beta2))?)?.detach();
            let m_hat = (&next_m * scale_m)?;
            let v_hat = (&next_v * scale_v)?;
            let denom = (v_hat.sqrt()? + self.eps)?;
            let update = ((m_hat / denom)? * lr)?;
            let cur = self.vars[i].as_tensor().detach();
            let next_theta = ((cur * wd_factor)? - update)?.detach();
            self.vars[i].set(&next_theta)?;
            self.m[i].set(&next_m)?;
            self.v[i].set(&next_v)?;
        }
        Ok(grad_norm)
    }

    pub fn zero_grad(&mut self) {
        self.has_grad.fill(false);
    }

    pub fn device(&self) -> Device {
        self.vars
            .first()
            .map(|v| v.device().clone())
            .unwrap_or(Device::Cpu)
    }
}
