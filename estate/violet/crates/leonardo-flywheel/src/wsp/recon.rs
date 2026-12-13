//! Full and orthogonal `Q8_0` reconstruction error metrics relative to `W_stage1` and `Delta`.
#![forbid(unsafe_code)]

use anyhow::{Result, bail};
use half::f16;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReconAccum {
    pub wsp_norm_sq: f64,
    pub delta_norm_sq: f64,
    pub full_err_sq: f64,
    pub full_err_dot_delta: f64,
    pub delta_err_sq: f64,
    pub delta_err_dot_delta: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReconMetrics {
    pub full_reconstruction_error: f64,
    pub full_reconstruction_rel_error: f64,
    pub orthogonal_reconstruction_error: f64,
    pub delta_orthogonal_error: f64,
}

fn quantize_deq_q8(blk: &[f32], out: &mut [f32; 32]) {
    let absmax = blk.iter().fold(0.0f32, |m, &w| m.max(w.abs()));
    let scale = absmax / 127.0;
    let deq_scale = {
        let s = f16::from_f32(scale).to_f32();
        if s > 0.0 { s } else { scale }
    };
    out.fill(0.0);
    if scale > 0.0 {
        let inv = 1.0 / scale;
        for (dst, &w) in out.iter_mut().zip(blk.iter()) {
            let q = (w * inv).round().clamp(-127.0, 127.0) as i8;
            *dst = (q as f32) * deq_scale;
        }
    }
}

pub fn accumulate_q8_recon(stage1: &[f32], wsp: &[f32], acc: &mut ReconAccum) -> Result<()> {
    if stage1.len() != wsp.len() {
        bail!("recon length mismatch: {} != {}", stage1.len(), wsp.len());
    }
    let (mut dq_s1, mut dq_wsp) = ([0.0f32; 32], [0.0f32; 32]);
    for (s1_blk, w_blk) in stage1.chunks(32).zip(wsp.chunks(32)) {
        quantize_deq_q8(s1_blk, &mut dq_s1);
        quantize_deq_q8(w_blk, &mut dq_wsp);
        for i in 0..s1_blk.len() {
            let s1 = s1_blk[i] as f64;
            let w = w_blk[i] as f64;
            let dw = w - s1;
            let e_full = (dq_wsp[i] as f64) - w;
            let e_delta = ((dq_wsp[i] as f64) - (dq_s1[i] as f64)) - dw;
            acc.wsp_norm_sq += w * w;
            acc.delta_norm_sq += dw * dw;
            acc.full_err_sq += e_full * e_full;
            acc.full_err_dot_delta += e_full * dw;
            acc.delta_err_sq += e_delta * e_delta;
            acc.delta_err_dot_delta += e_delta * dw;
        }
    }
    Ok(())
}

pub fn finalize_recon_metrics(acc: &ReconAccum, round4: fn(f64) -> f64) -> ReconMetrics {
    let full_err = acc.full_err_sq.sqrt();
    let wsp_norm = acc.wsp_norm_sq.sqrt();
    let rel_err = if wsp_norm > 1e-12 { full_err / wsp_norm } else { 0.0 };
    let (orth_sq, d_orth_sq) = if acc.delta_norm_sq > 1e-24 {
        let par_full = (acc.full_err_dot_delta * acc.full_err_dot_delta) / acc.delta_norm_sq;
        let par_delta = (acc.delta_err_dot_delta * acc.delta_err_dot_delta) / acc.delta_norm_sq;
        ((acc.full_err_sq - par_full).max(0.0), (acc.delta_err_sq - par_delta).max(0.0))
    } else {
        (acc.full_err_sq, acc.delta_err_sq)
    };
    ReconMetrics {
        full_reconstruction_error: round4(full_err),
        full_reconstruction_rel_error: round4(rel_err),
        orthogonal_reconstruction_error: round4(orth_sq.sqrt()),
        delta_orthogonal_error: round4(d_orth_sq.sqrt()),
    }
}
