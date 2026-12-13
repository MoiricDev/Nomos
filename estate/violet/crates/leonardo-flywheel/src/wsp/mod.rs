//! Pure-Rust Weight-Space Programming (`wsp/`) diagnostics, `Q8_0`-aware subspace operators,
//! and fail-closed safetensors + UQFF integrity auditing for Study X-45.
#![forbid(unsafe_code)]

pub mod audit;
pub mod operator;
pub mod profile;
pub mod recon;

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use half::{bf16, f16};
use safetensors::Dtype as StDtype;
use safetensors::tensor::{Metadata, TensorInfo};

use crate::sys_metrics::Rng64;

const MAX_ST_HEADER_BYTES: usize = 100_000_000;
const LINEAR_WEIGHT_SUFFIXES: &[&str] = &[
    "self_attn.q_proj.weight", "self_attn.k_proj.weight", "self_attn.v_proj.weight",
    "self_attn.o_proj.weight", "mlp.gate_proj.weight", "mlp.up_proj.weight", "mlp.down_proj.weight",
];

/// Streaming safetensors reader avoiding full-archive RAM copies on 3+ GB checkpoints.
pub struct StReader {
    file: File,
    data_start: u64,
    metadata: Metadata,
}

impl StReader {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let file_len = file.metadata()?.len();
        if file_len < 8 {
            bail!("safetensors file too small: {}", path.display());
        }
        let mut hdr_len_buf = [0u8; 8];
        file.read_exact(&mut hdr_len_buf)?;
        let hdr_len = usize::try_from(u64::from_le_bytes(hdr_len_buf))
            .map_err(|_| anyhow::anyhow!("safetensors header length overflow"))?;
        if hdr_len > MAX_ST_HEADER_BYTES {
            bail!("safetensors header exceeds {MAX_ST_HEADER_BYTES} bytes");
        }
        let mut hdr_bytes = vec![0u8; hdr_len];
        file.read_exact(&mut hdr_bytes)?;
        let metadata: Metadata = serde_json::from_slice(&hdr_bytes)
            .with_context(|| format!("parsing safetensors header in {}", path.display()))?;
        let expected_len = 8u64 + hdr_len as u64 + metadata.data_len() as u64;
        if file_len != expected_len {
            bail!("safetensors length mismatch in {}: {file_len} != {expected_len}", path.display());
        }
        Ok(Self { file, data_start: 8 + hdr_len as u64, metadata })
    }

    pub fn tensor_names(&self) -> Vec<String> {
        let mut names = self.metadata.offset_keys();
        names.sort();
        names
    }

    pub fn info(&self, name: &str) -> Option<&TensorInfo> { self.metadata.info(name) }
    pub fn file_metadata(&self) -> &Option<HashMap<String, String>> { self.metadata.metadata() }

    pub fn read_f32(&mut self, name: &str) -> Result<(Vec<usize>, Vec<f32>)> {
        let info = self.metadata.info(name)
            .with_context(|| format!("tensor `{name}` not found"))?.clone();
        let len = info.data_offsets.1 - info.data_offsets.0;
        let mut buf = vec![0u8; len];
        self.file.seek(SeekFrom::Start(self.data_start + info.data_offsets.0 as u64))?;
        self.file.read_exact(&mut buf)?;
        let vals = decode_bytes_to_f32(info.dtype, &buf)
            .with_context(|| format!("decoding tensor `{name}` ({:?})", info.dtype))?;
        Ok((info.shape, vals))
    }

    pub fn stream_raw_slice(&mut self, name: &str, out: &mut impl Write) -> Result<usize> {
        let info = self.metadata.info(name)
            .with_context(|| format!("tensor `{name}` not found"))?.clone();
        let total = info.data_offsets.1 - info.data_offsets.0;
        stream_file_slice(&mut self.file, self.data_start + info.data_offsets.0 as u64, total, out)?;
        Ok(total)
    }
}

pub fn stream_file_slice(src: &mut File, offset: u64, len: usize, out: &mut impl Write) -> Result<()> {
    src.seek(SeekFrom::Start(offset))?;
    let mut remaining = len;
    let mut buf = [0u8; 1 << 20];
    while remaining > 0 {
        let take = remaining.min(buf.len());
        src.read_exact(&mut buf[..take])?;
        out.write_all(&buf[..take])?;
        remaining -= take;
    }
    Ok(())
}

pub fn decode_bytes_to_f32(dtype: StDtype, bytes: &[u8]) -> Result<Vec<f32>> {
    match dtype {
        StDtype::BF16 => {
            let (chunks, rem) = bytes.as_chunks::<2>();
            if !rem.is_empty() { bail!("misaligned BF16 buffer"); }
            Ok(chunks.iter().map(|&c| bf16::from_le_bytes(c).to_f32()).collect())
        }
        StDtype::F16 => {
            let (chunks, rem) = bytes.as_chunks::<2>();
            if !rem.is_empty() { bail!("misaligned F16 buffer"); }
            Ok(chunks.iter().map(|&c| f16::from_le_bytes(c).to_f32()).collect())
        }
        StDtype::F32 => {
            let (chunks, rem) = bytes.as_chunks::<4>();
            if !rem.is_empty() { bail!("misaligned F32 buffer"); }
            Ok(chunks.iter().map(|&c| f32::from_le_bytes(c)).collect())
        }
        other => bail!("unsupported tensor dtype {other:?} (expected BF16/F16/F32)"),
    }
}

pub fn parse_linear_layer_weight(name: &str) -> Option<(usize, &'static str)> {
    let rest = name.strip_prefix("layers.").or_else(|| name.split_once(".layers.").map(|(_, r)| r))?;
    let (idx_str, tail) = rest.split_once('.')?;
    let layer_idx = idx_str.parse::<usize>().ok()?;
    let proj = LINEAR_WEIGHT_SUFFIXES.iter().copied().find(|&s| s == tail)?;
    Some((layer_idx, proj))
}

#[derive(Clone, Debug, Default)]
pub struct Q8TensorStats {
    pub num_elements: usize,
    pub total_blocks: usize,
    pub changed_blocks: usize,
    pub inflated_blocks: usize,
    pub max_block_inflation: f64,
    pub norm_base_sq: f64,
    pub norm_delta_sq: f64,
    pub q8_dot_delta: f64,
}

fn quantize_q8_block(blk: &[f32], q_out: &mut [i8; 32]) -> (f32, f16, f32) {
    let absmax = blk.iter().fold(0.0f32, |m, &w| m.max(w.abs()));
    let scale = absmax / 127.0;
    let scale_f16 = f16::from_f32(scale);
    let deq_scale = { let s = scale_f16.to_f32(); if s > 0.0 { s } else { scale } };
    q_out.fill(0);
    if scale > 0.0 {
        let inv = 1.0 / scale;
        for (dst, &w) in q_out.iter_mut().zip(blk.iter()) {
            *dst = (w * inv).round().clamp(-127.0, 127.0) as i8;
        }
    }
    (absmax, scale_f16, deq_scale)
}

pub fn block_inflation_ratio(absmax_base: f32, absmax_tuned: f32) -> f64 {
    if absmax_base > 1e-12 { absmax_tuned as f64 / absmax_base as f64 }
    else if absmax_tuned <= 1e-12 { 1.0 }
    else { 1e9 }
}

pub fn compute_q8_tensor_stats(base: &[f32], tuned: &[f32]) -> Result<Q8TensorStats> {
    if base.len() != tuned.len() {
        bail!("tensor length mismatch: {} != {}", base.len(), tuned.len());
    }
    let mut stats = Q8TensorStats {
        num_elements: base.len(),
        max_block_inflation: if base.is_empty() { 1.0 } else { 0.0 },
        ..Default::default()
    };
    let (mut q_b, mut q_t) = ([0i8; 32], [0i8; 32]);
    for (b_blk, t_blk) in base.chunks(32).zip(tuned.chunks(32)) {
        stats.total_blocks += 1;
        let (amax_b, sf16_b, deq_b) = quantize_q8_block(b_blk, &mut q_b);
        let (amax_t, sf16_t, deq_t) = quantize_q8_block(t_blk, &mut q_t);
        if q_b != q_t || sf16_b.to_bits() != sf16_t.to_bits()
            || (sf16_b.to_bits() == 0 && (amax_b - amax_t).abs() > 0.0)
        {
            stats.changed_blocks += 1;
        }
        let inf = block_inflation_ratio(amax_b, amax_t);
        if inf > 1.05 { stats.inflated_blocks += 1; }
        stats.max_block_inflation = stats.max_block_inflation.max(inf);
        for i in 0..b_blk.len() {
            let (bv, dv) = (b_blk[i] as f64, (t_blk[i] as f64) - (b_blk[i] as f64));
            stats.norm_base_sq += bv * bv;
            stats.norm_delta_sq += dv * dv;
            let dq = (q_t[i] as f64) * (deq_t as f64) - (q_b[i] as f64) * (deq_b as f64);
            stats.q8_dot_delta += dq * dv;
        }
    }
    Ok(stats)
}

pub fn safe_q8_retention(q8_dot_delta: f64, norm_delta_sq: f64) -> f64 {
    if norm_delta_sq <= 1e-24 { return 0.0; }
    let r = q8_dot_delta / norm_delta_sq;
    if r.is_finite() { r.clamp(-10.0, 10.0) } else { 0.0 }
}

/// Two-pass Modified Gram-Schmidt orthonormalizing `[n_rows, k]` columns; returns `k x k` `R`.
fn orthonormalize_cols(buf: &mut [f32], n_rows: usize, k: usize) -> Vec<f64> {
    let mut r_mat = vec![0.0f64; k * k];
    for c in 0..k {
        for _ in 0..2 {
            let mut dots = vec![0.0f64; c];
            for row in 0..n_rows {
                let vc = buf[row * k + c] as f64;
                for j in 0..c { dots[j] += (buf[row * k + j] as f64) * vc; }
            }
            for j in 0..c { r_mat[j * k + c] += dots[j]; }
            for row in 0..n_rows {
                let mut v = buf[row * k + c] as f64;
                for j in 0..c { v -= dots[j] * (buf[row * k + j] as f64); }
                buf[row * k + c] = v as f32;
            }
        }
        let norm = (0..n_rows).map(|r| (buf[r * k + c] as f64).powi(2)).sum::<f64>().sqrt();
        if norm > 1e-12 {
            r_mat[c * k + c] = norm;
            let inv = (1.0 / norm) as f32;
            for r in 0..n_rows { buf[r * k + c] *= inv; }
        } else {
            for r in 0..n_rows { buf[r * k + c] = 0.0; }
        }
    }
    r_mat
}

fn matmul_ab(a: &[f32], rows: usize, cols: usize, right: &[f32], out: &mut [f32], k: usize, transpose: bool) {
    out.fill(0.0);
    for i in 0..rows {
        let a_row = &a[i * cols..(i + 1) * cols];
        if !transpose {
            let o_row = &mut out[i * k..(i + 1) * k];
            for j in 0..cols {
                let av = a_row[j];
                for c in 0..k { o_row[c] += av * right[j * k + c]; }
            }
        } else {
            let r_row = &right[i * k..(i + 1) * k];
            for j in 0..cols {
                let av = a_row[j];
                for c in 0..k { out[j * k + c] += av * r_row[c]; }
            }
        }
    }
}

/// Deterministic Hestenes one-sided Jacobi SVD on a small `k x k` (`k <= 8`) matrix.
fn jacobi_small_svs(r_mat: &mut [f64], k: usize) -> Vec<f64> {
    for _ in 0..16 {
        for p in 0..k {
            for q in (p + 1)..k {
                let (mut alpha, mut beta, mut gamma) = (0.0f64, 0.0f64, 0.0f64);
                for row in 0..k {
                    let (rp, rq) = (r_mat[row * k + p], r_mat[row * k + q]);
                    alpha += rp * rp; beta += rq * rq; gamma += rp * rq;
                }
                if gamma.abs() <= 1e-14 * (alpha * beta).sqrt() { continue; }
                let zeta = (beta - alpha) / (2.0 * gamma);
                let t = zeta.signum() / (zeta.abs() + (1.0 + zeta * zeta).sqrt());
                let (c, s) = (1.0 / (1.0 + t * t).sqrt(), t / (1.0 + t * t).sqrt());
                for row in 0..k {
                    let (rp, rq) = (r_mat[row * k + p], r_mat[row * k + q]);
                    r_mat[row * k + p] = c * rp - s * rq;
                    r_mat[row * k + q] = s * rp + c * rq;
                }
            }
        }
    }
    let mut svs: Vec<f64> = (0..k).map(|c| (0..k).map(|r| r_mat[r * k + c].powi(2)).sum::<f64>().sqrt()).collect();
    svs.sort_by(|a, b| b.total_cmp(a));
    svs
}

/// Deterministic orthogonalized block power iteration returning `(right_q [cols, k], svs, k)`.
pub fn block_power_subspace(
    mat: &[f32], rows: usize, cols: usize, k_req: usize, iters: usize, seed: u64,
) -> (Vec<f32>, Vec<f64>, usize) {
    let k = k_req.min(rows).min(cols);
    if k == 0 || mat.is_empty() { return (Vec::new(), Vec::new(), 0); }
    let mut rng = Rng64::new(seed);
    let mut q: Vec<f32> = (0..(cols * k)).map(|_| rng.next_f32_uniform(1.0)).collect();
    orthonormalize_cols(&mut q, cols, k);
    let mut p = vec![0.0f32; rows * k];
    for _ in 0..iters.max(1) {
        matmul_ab(mat, rows, cols, &q, &mut p, k, false);
        orthonormalize_cols(&mut p, rows, k);
        matmul_ab(mat, rows, cols, &p, &mut q, k, true);
        orthonormalize_cols(&mut q, cols, k);
    }
    matmul_ab(mat, rows, cols, &q, &mut p, k, false);
    let mut r_mat = orthonormalize_cols(&mut p, rows, k);
    (q, jacobi_small_svs(&mut r_mat, k), k)
}

/// In-place projection of row-major `[rows, cols]` matrix onto its top-`r` singular subspace.
pub fn project_top_r_subspace(mat: &mut [f32], rows: usize, cols: usize, r: usize, iters: usize, seed: u64) {
    if r == 0 { mat.fill(0.0); return; }
    if r >= rows.min(cols) { return; }
    let (q, _, k) = block_power_subspace(mat, rows, cols, r, iters, seed);
    if k == 0 { return; }
    let mut p = vec![0.0f32; rows * k];
    matmul_ab(mat, rows, cols, &q, &mut p, k, false);
    for i in 0..rows {
        let p_row = &p[i * k..(i + 1) * k];
        let out_row = &mut mat[i * cols..(i + 1) * cols];
        for j in 0..cols {
            out_row[j] = (0..k).map(|c| p_row[c] * q[j * k + c]).sum();
        }
    }
}

pub fn round4(v: f64) -> f64 { if !v.is_finite() { 0.0 } else { (v * 10_000.0).round() / 10_000.0 } }

pub fn copy_aux_model_files(primary_dir: &Path, fallback_dir: &Path, out_dir: &Path) -> Result<()> {
    const AUX: &[&str] = &[
        "config.json", "generation_config.json", "tokenizer.json",
        "tokenizer_config.json", "vocab.json", "merges.txt", "special_tokens_map.json",
    ];
    for name in AUX {
        let (p1, p2) = (primary_dir.join(name), fallback_dir.join(name));
        if p1.is_file() { fs::copy(&p1, out_dir.join(name))?; }
        else if p2.is_file() { fs::copy(&p2, out_dir.join(name))?; }
    }
    Ok(())
}
