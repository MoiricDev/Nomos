//! Pure-Rust `Q8_0`-aware Weight-Space Operator (`wsp-apply`):
//! applies allowlisted SVD subspace projection, optional rank-`<=4` donor merge,
//! layer scaling, and per-32-weight-block `Q8_0` inflation clamping in streaming `BF16`.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use half::bf16;
use safetensors::Dtype as StDtype;
use safetensors::tensor::{Metadata, TensorInfo};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::sys_metrics::{sha256_bytes, sha256_file};
use crate::wsp::{
    StReader, compute_q8_tensor_stats, copy_aux_model_files, parse_linear_layer_weight,
    project_top_r_subspace, round4, safe_q8_retention, stream_file_slice,
};

const SVD_ITERS: usize = 8;
const SVD_SEED: u64 = 42;
const MAX_DONOR_RANK: usize = 4;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubspaceDonor {
    pub dir: String,
    #[serde(default)]
    pub donor_sha256: Option<String>,
    pub scale: f64,
    pub rank: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WspRecipe {
    pub name: String,
    pub parent_sha256: String,
    pub allowlist_substrings: Vec<String>,
    pub layer_scales: BTreeMap<usize, f64>,
    pub default_scale: f64,
    pub svd_denoise_rank: Option<usize>,
    pub q8_max_block_inflation: Option<f64>,
    pub subspace_donor: Option<SubspaceDonor>,
    pub hypothesis: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WspReceipt {
    pub schema: String,
    pub recipe_name: String,
    pub hypothesis: String,
    pub recipe_sha256: String,
    pub parent_dir: String,
    pub parent_weights_sha256: String,
    pub tuned_dir: String,
    pub tuned_weights_sha256: String,
    #[serde(default)]
    pub donor_dir: Option<String>,
    #[serde(default)]
    pub donor_weights_sha256: Option<String>,
    pub out_weights_sha256: String,
    pub touched_tensors: usize,
    pub touched_blocks: usize,
    pub changed_q8_blocks: usize,
    pub total_allowlisted_blocks: usize,
    pub inflated_blocks: usize,
    pub max_block_inflation: f64,
    pub q8_signal_retention: f64,
}

enum OutTensorSrc {
    BaseCopy { dtype: StDtype, shape: Vec<usize>, byte_len: usize },
    StagedBf16 { shape: Vec<usize>, offset: u64, byte_len: usize },
}

impl OutTensorSrc {
    fn dtype(&self) -> StDtype {
        match self { Self::BaseCopy { dtype, .. } => *dtype, Self::StagedBf16 { .. } => StDtype::BF16 }
    }
    fn shape(&self) -> &[usize] {
        match self { Self::BaseCopy { shape, .. } | Self::StagedBf16 { shape, .. } => shape }
    }
    fn byte_len(&self) -> usize {
        match self { Self::BaseCopy { byte_len, .. } | Self::StagedBf16 { byte_len, .. } => *byte_len }
    }
}

fn clamp_and_quantize_bf16(
    w_base: &[f32],
    delta: &[f32],
    max_inf_opt: Option<f64>,
) -> (Vec<bf16>, Vec<f32>, usize) {
    let (mut out_bf16, mut out_f32) = (Vec::with_capacity(w_base.len()), Vec::with_capacity(w_base.len()));
    let mut touched_blocks = 0usize;
    for (b_blk, d_blk) in w_base.chunks(32).zip(delta.chunks(32)) {
        let absmax_b = b_blk.iter().fold(0.0f32, |m, &w| m.max(w.abs()));
        let mut blk_touched = false;
        for i in 0..b_blk.len() {
            let cand = b_blk[i] + d_blk[i];
            let mut bf = if let Some(max_inf) = max_inf_opt {
                if absmax_b <= 1e-12 {
                    bf16::ZERO
                } else {
                    let amax64 = absmax_b as f64;
                    let clamped = if (cand.abs() as f64) > max_inf * amax64 {
                        let cap = (max_inf * amax64) as f32;
                        cand.clamp(-cap, cap)
                    } else { cand };
                    let mut v = bf16::from_f32(clamped);
                    while (v.to_f32().abs() as f64) / amax64 > max_inf && (v.to_bits() & 0x7fff) > 0 {
                        v = bf16::from_bits(v.to_bits() - 1);
                    }
                    v
                }
            } else { bf16::from_f32(cand) };
            if !bf.is_finite() { bf = bf16::from_f32(b_blk[i]); }
            if bf.to_bits() != bf16::from_f32(b_blk[i]).to_bits() { blk_touched = true; }
            out_bf16.push(bf);
            out_f32.push(bf.to_f32());
        }
        if blk_touched { touched_blocks += 1; }
    }
    (out_bf16, out_f32, touched_blocks)
}

fn mat_dims(shape: &[usize], len: usize) -> (usize, usize) {
    if shape.len() == 2 { (shape[0], shape[1]) } else { (1, len) }
}

#[allow(clippy::too_many_arguments)]
fn write_train_receipt(
    base_dir: &Path, tuned_dir: &Path, out_dir: &Path,
    recipe: &WspRecipe, recipe_sha: &str, parent_sha: &str, donor_sha: Option<&str>, out_sha: &str,
) -> Result<()> {
    let (base_tr, tuned_tr) = (base_dir.join("train_receipt.json"), tuned_dir.join("train_receipt.json"));
    let src = if tuned_tr.is_file() { Some(tuned_tr) } else if base_tr.is_file() { Some(base_tr) } else { None };
    let mut doc = src
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({}));
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("schema".into(), json!("violet-x45-wsp-train-receipt-v1"));
        obj.insert("wsp_recipe_name".into(), json!(recipe.name));
        obj.insert("wsp_recipe_sha256".into(), json!(recipe_sha));
        obj.insert("parent_weights_sha256".into(), json!(parent_sha));
        if let Some(dsha) = donor_sha {
            obj.insert("donor_weights_sha256".into(), json!(dsha));
        }
        obj.insert("merged_weights_sha256".into(), json!(out_sha));
        obj.insert("base_dir".into(), json!(base_dir.display().to_string()));
        obj.insert("tuned_dir".into(), json!(tuned_dir.display().to_string()));
    }
    fs::write(out_dir.join("train_receipt.json"), serde_json::to_string_pretty(&doc)? + "\n")?;
    Ok(())
}

fn write_streaming_safetensors(
    out_path: &Path, stage_path: &Path, base_rdr: &mut StReader,
    mut sources: Vec<(String, OutTensorSrc)>, meta_opt: Option<HashMap<String, String>>,
) -> Result<()> {
    sources.sort_by(|(ln, l), (rn, r)| r.dtype().cmp(&l.dtype()).then_with(|| ln.cmp(rn)));
    let (mut offset, mut infos) = (0usize, Vec::with_capacity(sources.len()));
    for (name, src) in &sources {
        let len = src.byte_len();
        infos.push((name.clone(), TensorInfo { dtype: src.dtype(), shape: src.shape().to_vec(), data_offsets: (offset, offset + len) }));
        offset += len;
    }
    let metadata = Metadata::new(meta_opt, infos).map_err(|e| anyhow::anyhow!("safetensors metadata: {e}"))?;
    let mut hdr = serde_json::to_string(&metadata)?.into_bytes();
    hdr.resize(hdr.len().next_multiple_of(8), b' ');
    let hdr_len = hdr.len() as u64;

    let tmp_path = out_path.with_extension("safetensors.tmp");
    let mut stage_f = File::open(stage_path)?;
    {
        let mut w = BufWriter::with_capacity(1 << 20, File::create(&tmp_path)?);
        w.write_all(&hdr_len.to_le_bytes())?;
        w.write_all(&hdr)?;
        for (name, src) in &sources {
            match src {
                OutTensorSrc::BaseCopy { .. } => { base_rdr.stream_raw_slice(name, &mut w)?; }
                OutTensorSrc::StagedBf16 { offset, byte_len, .. } => {
                    stream_file_slice(&mut stage_f, *offset, *byte_len, &mut w)?;
                }
            }
        }
        w.flush()?;
    }
    fs::rename(&tmp_path, out_path)?;
    Ok(())
}

pub fn run_wsp_apply(base_dir: &Path, tuned_dir: &Path, recipe_path: &Path, out_dir: &Path) -> Result<WspReceipt> {
    let recipe_bytes = fs::read(recipe_path).with_context(|| format!("reading {}", recipe_path.display()))?;
    let recipe_sha256 = sha256_bytes(&recipe_bytes);
    let recipe: WspRecipe = serde_json::from_slice(&recipe_bytes)
        .with_context(|| format!("parsing recipe {}", recipe_path.display()))?;
    if let Some(max_inf) = recipe.q8_max_block_inflation && max_inf < 1.0 {
        bail!("invalid q8_max_block_inflation {max_inf} (must be >= 1.0)");
    }
    if let Some(ref d) = recipe.subspace_donor && (d.rank == 0 || d.rank > MAX_DONOR_RANK) {
        bail!("subspace_donor rank {} must be in 1..={MAX_DONOR_RANK}", d.rank);
    }

    let (base_st, tuned_st) = (base_dir.join("model.safetensors"), tuned_dir.join("model.safetensors"));
    let (parent_weights_sha256, tuned_weights_sha256) = (sha256_file(&base_st)?, sha256_file(&tuned_st)?);
    if recipe.parent_sha256 != parent_weights_sha256 {
        bail!("recipe parent_sha256 mismatch: {} != {parent_weights_sha256}", recipe.parent_sha256);
    }

    let (mut base_rdr, mut tuned_rdr) = (StReader::open(&base_st)?, StReader::open(&tuned_st)?);
    let (donor_dir, donor_weights_sha256, mut donor_rdr) = match &recipe.subspace_donor {
        Some(d) => {
            let donor_st = Path::new(&d.dir).join("model.safetensors");
            let actual_sha = sha256_file(&donor_st)?;
            let pinned = d.donor_sha256.as_deref()
                .ok_or_else(|| anyhow::anyhow!("subspace_donor requires pinned donor_sha256"))?;
            if pinned != actual_sha {
                bail!("subspace_donor donor_sha256 mismatch: {pinned} != {actual_sha}");
            }
            (Some(d.dir.clone()), Some(actual_sha), Some(StReader::open(&donor_st)?))
        }
        None => (None, None, None),
    };

    fs::create_dir_all(out_dir)?;
    let stage_path = out_dir.join(".wsp_stage.bin");
    let mut stage_w = BufWriter::with_capacity(1 << 20, File::create(&stage_path)?);
    let mut stage_off = 0u64;

    let names = base_rdr.tensor_names();
    let mut out_sources = Vec::with_capacity(names.len());
    let (mut touched_tensors, mut touched_blocks, mut changed_q8_blocks) = (0usize, 0usize, 0usize);
    let (mut total_allowlisted_blocks, mut inflated_blocks) = (0usize, 0usize);
    let (mut max_inf, mut tot_delta_sq, mut tot_q8_dot) = (1.0f64, 0.0f64, 0.0f64);

    for name in &names {
        let info = base_rdr.info(name).context("missing tensor info")?.clone();
        let allowlisted = parse_linear_layer_weight(name).is_some()
            && recipe.allowlist_substrings.iter().any(|s| name.contains(s.as_str()));
        if !allowlisted {
            if matches!(info.dtype, StDtype::F16 | StDtype::F32) {
                let (shape, vals) = base_rdr.read_f32(name)?;
                let byte_len = vals.len() * 2;
                for v in vals { stage_w.write_all(&bf16::from_f32(v).to_le_bytes())?; }
                out_sources.push((name.clone(), OutTensorSrc::StagedBf16 { shape, offset: stage_off, byte_len }));
                stage_off += byte_len as u64;
            } else {
                let byte_len = info.data_offsets.1 - info.data_offsets.0;
                out_sources.push((name.clone(), OutTensorSrc::BaseCopy { dtype: info.dtype, shape: info.shape, byte_len }));
            }
            continue;
        }

        let (layer_idx, _) = parse_linear_layer_weight(name).expect("allowlisted linear");
        let (b_shape, w_base) = base_rdr.read_f32(name)?;
        let (t_shape, w_tuned) = tuned_rdr.read_f32(name)?;
        if b_shape != t_shape { bail!("shape mismatch on `{name}`: {b_shape:?} != {t_shape:?}"); }
        let mut delta: Vec<f32> = w_tuned.iter().zip(w_base.iter()).map(|(t, b)| t - b).collect();
        let (rows, cols) = mat_dims(&b_shape, delta.len());
        if let (Some(donor), Some(drdr)) = (&recipe.subspace_donor, donor_rdr.as_mut()) {
            let (d_shape, w_donor) = drdr.read_f32(name)?;
            if d_shape != b_shape { bail!("donor shape mismatch on `{name}`: {d_shape:?} != {b_shape:?}"); }
            let mut delta2: Vec<f32> = w_donor.iter().zip(w_base.iter()).map(|(d, b)| d - b).collect();
            project_top_r_subspace(&mut delta2, rows, cols, donor.rank, SVD_ITERS, SVD_SEED);
            let ds = donor.scale as f32;
            for (d, d2) in delta.iter_mut().zip(delta2.iter()) { *d += *d2 * ds; }
        }
        if let Some(r) = recipe.svd_denoise_rank {
            project_top_r_subspace(&mut delta, rows, cols, r, SVD_ITERS, SVD_SEED);
        }
        let scale = recipe.layer_scales.get(&layer_idx).copied().unwrap_or(recipe.default_scale) as f32;
        for d in &mut delta { *d *= scale; }

        let (out_bf16, out_f32, t_blks) = clamp_and_quantize_bf16(&w_base, &delta, recipe.q8_max_block_inflation);
        let q8 = compute_q8_tensor_stats(&w_base, &out_f32)?;
        if t_blks > 0 { touched_tensors += 1; }
        touched_blocks += t_blks; changed_q8_blocks += q8.changed_blocks;
        total_allowlisted_blocks += q8.total_blocks; inflated_blocks += q8.inflated_blocks;
        max_inf = max_inf.max(q8.max_block_inflation);
        tot_delta_sq += q8.norm_delta_sq; tot_q8_dot += q8.q8_dot_delta;

        let byte_len = out_bf16.len() * 2;
        for v in out_bf16 { stage_w.write_all(&v.to_le_bytes())?; }
        out_sources.push((name.clone(), OutTensorSrc::StagedBf16 { shape: b_shape, offset: stage_off, byte_len }));
        stage_off += byte_len as u64;
    }

    stage_w.flush()?; drop(stage_w);
    let out_st = out_dir.join("model.safetensors");
    let mut meta = base_rdr.file_metadata().clone().unwrap_or_default();
    meta.entry("format".into()).or_insert_with(|| "pt".into());
    write_streaming_safetensors(&out_st, &stage_path, &mut base_rdr, out_sources, Some(meta))?;
    let _ = fs::remove_file(&stage_path);
    let _ = StReader::open(&out_st)?;
    let out_weights_sha256 = sha256_file(&out_st)?;

    copy_aux_model_files(base_dir, tuned_dir, out_dir)?;
    write_train_receipt(base_dir, tuned_dir, out_dir, &recipe, &recipe_sha256, &parent_weights_sha256, donor_weights_sha256.as_deref(), &out_weights_sha256)?;

    let receipt = WspReceipt {
        schema: "violet-x45-wsp-apply-receipt-v1".into(),
        recipe_name: recipe.name, hypothesis: recipe.hypothesis, recipe_sha256,
        parent_dir: base_dir.display().to_string(), parent_weights_sha256,
        tuned_dir: tuned_dir.display().to_string(), tuned_weights_sha256,
        donor_dir, donor_weights_sha256, out_weights_sha256,
        touched_tensors, touched_blocks, changed_q8_blocks, total_allowlisted_blocks,
        inflated_blocks, max_block_inflation: round4(max_inf),
        q8_signal_retention: round4(safe_q8_retention(tot_q8_dot, tot_delta_sq)),
    };
    fs::write(out_dir.join("wsp_receipt.json"), serde_json::to_string_pretty(&receipt)? + "\n")?;
    Ok(receipt)
}
