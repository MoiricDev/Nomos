//! Pure-Rust Weight-Space Profiler (`wsp-profile`) for `BF16/F16/F32` safetensors checkpoints:
//! computes `delta = W_tuned - W_base`, top-8 singular values via deterministic block power
//! iteration (`seed=42`), effective spectral rank, and exact 32-weight `Q8_0` block diagnostics.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::sys_metrics::sha256_file;
use crate::wsp::{
    StReader, block_power_subspace, compute_q8_tensor_stats, parse_linear_layer_weight, round4,
    safe_q8_retention,
};

const TOP_SV_K: usize = 8;
const POWER_ITERS: usize = 8;
const SVD_SEED: u64 = 42;
const TOP_LIST_LIMIT: usize = 16;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TensorProfileSummary {
    pub name: String,
    pub layer_idx: usize,
    pub projection: String,
    pub shape: Vec<usize>,
    pub base_frob: f64,
    pub delta_frob: f64,
    pub relative_change: f64,
    pub top_svs: Vec<f64>,
    pub effective_spectral_rank: f64,
    pub residual_energy_ratio: f64,
    pub total_blocks: usize,
    pub changed_blocks: usize,
    pub inflated_blocks: usize,
    pub max_block_inflation: f64,
    pub q8_signal_retention: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayerProfileSummary {
    pub layer_idx: usize,
    pub tensor_count: usize,
    pub base_frob: f64,
    pub delta_frob: f64,
    pub relative_change: f64,
    pub total_blocks: usize,
    pub changed_blocks: usize,
    pub inflated_blocks: usize,
    pub max_block_inflation: f64,
    pub q8_signal_retention: f64,
    pub mean_effective_rank: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WspProfileReport {
    pub schema: String,
    pub base_dir: String,
    pub tuned_dir: String,
    pub base_weights_sha256: String,
    pub tuned_weights_sha256: String,
    pub linear_tensor_count: usize,
    pub total_blocks: usize,
    pub changed_blocks: usize,
    pub inflated_blocks: usize,
    pub max_block_inflation: f64,
    pub total_base_frob: f64,
    pub total_delta_frob: f64,
    pub relative_change: f64,
    pub q8_signal_retention: f64,
    pub layer_summaries: Vec<LayerProfileSummary>,
    pub worst_inflated_tensors: Vec<TensorProfileSummary>,
    pub top_sv_tensors: Vec<TensorProfileSummary>,
}

#[derive(Default)]
struct LayerAcc {
    tensor_count: usize,
    base_sq: f64,
    delta_sq: f64,
    q8_dot: f64,
    total_blocks: usize,
    changed_blocks: usize,
    inflated_blocks: usize,
    max_inflation: f64,
    eff_rank_sum: f64,
}

fn spectral_metrics(top_svs: &[f64], norm_delta_sq: f64) -> (f64, f64) {
    if norm_delta_sq <= 1e-24 || top_svs.is_empty() {
        return (0.0, 0.0);
    }
    let sum_s: f64 = top_svs.iter().sum();
    let sum_s2: f64 = top_svs.iter().map(|s| s * s).sum();
    let eff_rank = if sum_s2 > 1e-24 {
        (sum_s * sum_s) / sum_s2
    } else {
        0.0
    };
    let residual_ratio = ((norm_delta_sq - sum_s2).max(0.0) / norm_delta_sq).clamp(0.0, 1.0);
    (eff_rank, residual_ratio)
}

fn mat_dims(shape: &[usize], len: usize) -> (usize, usize) {
    if shape.len() == 2 {
        (shape[0], shape[1])
    } else {
        (1, len)
    }
}

pub fn run_wsp_profile(base_dir: &Path, tuned_dir: &Path, out_json: &Path) -> Result<WspProfileReport> {
    let base_st = base_dir.join("model.safetensors");
    let tuned_st = tuned_dir.join("model.safetensors");
    let base_weights_sha256 = sha256_file(&base_st)?;
    let tuned_weights_sha256 = sha256_file(&tuned_st)?;

    let mut base_rdr = StReader::open(&base_st)?;
    let mut tuned_rdr = StReader::open(&tuned_st)?;
    let names = base_rdr.tensor_names();

    let mut layers: BTreeMap<usize, LayerAcc> = BTreeMap::new();
    let mut tensor_summaries = Vec::new();
    let (mut tot_base_sq, mut tot_delta_sq, mut tot_q8_dot) = (0.0f64, 0.0f64, 0.0f64);
    let (mut tot_blocks, mut tot_changed, mut tot_inflated) = (0usize, 0usize, 0usize);
    let mut max_inf = 1.0f64;

    for name in &names {
        let Some((layer_idx, proj)) = parse_linear_layer_weight(name) else {
            continue;
        };
        if tuned_rdr.info(name).is_none() {
            bail!("tuned checkpoint missing linear tensor `{name}`");
        }
        let (b_shape, w_base) = base_rdr.read_f32(name)?;
        let (t_shape, w_tuned) = tuned_rdr.read_f32(name)?;
        if b_shape != t_shape {
            bail!("shape mismatch on `{name}`: {b_shape:?} != {t_shape:?}");
        }
        let stats = compute_q8_tensor_stats(&w_base, &w_tuned)
            .with_context(|| format!("Q8 stats for `{name}`"))?;

        let delta: Vec<f32> = w_tuned.iter().zip(w_base.iter()).map(|(t, b)| t - b).collect();
        let top_svs_raw = if stats.norm_delta_sq > 1e-24 {
            let (rows, cols) = mat_dims(&b_shape, delta.len());
            let (_, svs, _) = block_power_subspace(&delta, rows, cols, TOP_SV_K, POWER_ITERS, SVD_SEED);
            svs
        } else {
            vec![0.0; TOP_SV_K.min(b_shape.iter().copied().min().unwrap_or(0))]
        };
        let (eff_rank, res_ratio) = spectral_metrics(&top_svs_raw, stats.norm_delta_sq);

        let base_frob = stats.norm_base_sq.sqrt();
        let delta_frob = stats.norm_delta_sq.sqrt();
        let rel_change = if base_frob > 1e-12 { delta_frob / base_frob } else { 0.0 };
        let retention = safe_q8_retention(stats.q8_dot_delta, stats.norm_delta_sq);

        tot_base_sq += stats.norm_base_sq;
        tot_delta_sq += stats.norm_delta_sq;
        tot_q8_dot += stats.q8_dot_delta;
        tot_blocks += stats.total_blocks;
        tot_changed += stats.changed_blocks;
        tot_inflated += stats.inflated_blocks;
        max_inf = max_inf.max(stats.max_block_inflation);

        let lacc = layers.entry(layer_idx).or_default();
        lacc.tensor_count += 1;
        lacc.base_sq += stats.norm_base_sq;
        lacc.delta_sq += stats.norm_delta_sq;
        lacc.q8_dot += stats.q8_dot_delta;
        lacc.total_blocks += stats.total_blocks;
        lacc.changed_blocks += stats.changed_blocks;
        lacc.inflated_blocks += stats.inflated_blocks;
        lacc.max_inflation = lacc.max_inflation.max(stats.max_block_inflation);
        lacc.eff_rank_sum += eff_rank;

        tensor_summaries.push(TensorProfileSummary {
            name: name.clone(),
            layer_idx,
            projection: proj.to_string(),
            shape: b_shape,
            base_frob: round4(base_frob),
            delta_frob: round4(delta_frob),
            relative_change: round4(rel_change),
            top_svs: top_svs_raw.into_iter().map(round4).collect(),
            effective_spectral_rank: round4(eff_rank),
            residual_energy_ratio: round4(res_ratio),
            total_blocks: stats.total_blocks,
            changed_blocks: stats.changed_blocks,
            inflated_blocks: stats.inflated_blocks,
            max_block_inflation: round4(stats.max_block_inflation),
            q8_signal_retention: round4(retention),
        });
    }

    if tensor_summaries.is_empty() {
        bail!("no linear layer weights found in {}", base_st.display());
    }

    let layer_summaries: Vec<LayerProfileSummary> = layers
        .into_iter()
        .map(|(layer_idx, a)| {
            let bf = a.base_sq.sqrt();
            let df = a.delta_sq.sqrt();
            LayerProfileSummary {
                layer_idx,
                tensor_count: a.tensor_count,
                base_frob: round4(bf),
                delta_frob: round4(df),
                relative_change: round4(if bf > 1e-12 { df / bf } else { 0.0 }),
                total_blocks: a.total_blocks,
                changed_blocks: a.changed_blocks,
                inflated_blocks: a.inflated_blocks,
                max_block_inflation: round4(a.max_inflation.max(1.0)),
                q8_signal_retention: round4(safe_q8_retention(a.q8_dot, a.delta_sq)),
                mean_effective_rank: round4(a.eff_rank_sum / (a.tensor_count.max(1) as f64)),
            }
        })
        .collect();

    let mut worst_inflated = tensor_summaries.clone();
    worst_inflated.sort_by(|a, b| {
        b.max_block_inflation
            .total_cmp(&a.max_block_inflation)
            .then_with(|| b.delta_frob.total_cmp(&a.delta_frob))
            .then_with(|| a.name.cmp(&b.name))
    });
    worst_inflated.truncate(TOP_LIST_LIMIT);

    let mut top_sv = tensor_summaries;
    top_sv.sort_by(|a, b| {
        let sa = a.top_svs.first().copied().unwrap_or(0.0);
        let sb = b.top_svs.first().copied().unwrap_or(0.0);
        sb.total_cmp(&sa)
            .then_with(|| b.delta_frob.total_cmp(&a.delta_frob))
            .then_with(|| a.name.cmp(&b.name))
    });
    top_sv.truncate(TOP_LIST_LIMIT);

    let total_base_frob = tot_base_sq.sqrt();
    let total_delta_frob = tot_delta_sq.sqrt();
    let report = WspProfileReport {
        schema: "violet-x45-wsp-profile-v1".into(),
        base_dir: base_dir.display().to_string(),
        tuned_dir: tuned_dir.display().to_string(),
        base_weights_sha256,
        tuned_weights_sha256,
        linear_tensor_count: names.iter().filter(|n| parse_linear_layer_weight(n).is_some()).count(),
        total_blocks: tot_blocks,
        changed_blocks: tot_changed,
        inflated_blocks: tot_inflated,
        max_block_inflation: round4(max_inf),
        total_base_frob: round4(total_base_frob),
        total_delta_frob: round4(total_delta_frob),
        relative_change: round4(if total_base_frob > 1e-12 {
            total_delta_frob / total_base_frob
        } else {
            0.0
        }),
        q8_signal_retention: round4(safe_q8_retention(tot_q8_dot, tot_delta_sq)),
        layer_summaries,
        worst_inflated_tensors: worst_inflated,
        top_sv_tensors: top_sv,
    };

    if let Some(parent) = out_json.parent() && !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent)?;
    }
    fs::write(out_json, serde_json::to_string_pretty(&report)? + "\n")?;
    Ok(report)
}
