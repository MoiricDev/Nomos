//! Dataset deserialization (zero `leonardo-lexical`/`z3` dep), ChatML tokenization,
//! contrastive margin loss math, telemetry, SHA-256, and deterministic PRNG.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokenizers::Tokenizer;

pub const QWEN_EOS_TOKEN_ID: u32 = 151_645;

#[derive(Clone, Debug, Deserialize)]
pub struct OverlapAudit {
    pub train_count: usize,
    pub unique_train_prose: usize,
    pub id_overlap_dev: usize,
    pub id_overlap_confirm: usize,
    pub prose_overlap_dev: usize,
    pub prose_overlap_confirm: usize,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AcceptExample {
    pub cluster_id: String,
    pub user_prompt: String,
    pub target_json: String,
    pub gate_verified: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ContrastivePair {
    pub cluster_id: String,
    pub negative_kind: String,
    pub user_prompt: String,
    pub rejected_json: String,
    pub target_json: String,
    pub is_gate_repair: bool,
    pub repair_user_prompt: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FlywheelDataset {
    pub schema: String,
    pub system_prompt: String,
    pub overlap_audit: OverlapAudit,
    pub accept_examples: Vec<AcceptExample>,
    pub contrastive_pairs: Vec<ContrastivePair>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EpochMetric {
    pub epoch: usize,
    pub examples: usize,
    pub mean_sft_loss: f64,
    pub mean_margin_loss: f64,
    pub contrastive_pair_acc: f64,
    pub elapsed_s: f64,
    pub peak_gpu_mem_mib: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ColabTrainReceipt {
    pub schema: String,
    pub backend: String,
    pub gpu_name: String,
    pub gpu_driver: String,
    pub base_repo: String,
    pub base_revision: Option<String>,
    pub base_num_layers: usize,
    pub base_hidden_size: usize,
    pub dataset_source: String,
    pub dataset_schema: String,
    pub dataset_sha256: String,
    pub dataset_accept_count: usize,
    pub lora_layer_range: String,
    pub lora_r: usize,
    pub lora_alpha: f64,
    pub trainable_params: usize,
    pub merged_linear_count: usize,
    pub epochs: usize,
    pub grad_accum: usize,
    pub lr_max: f64,
    pub contrastive_weight: f64,
    pub margin_beta: f64,
    pub margin_gamma: f64,
    pub total_optimizer_steps: usize,
    pub epoch_logs: Vec<EpochMetric>,
    pub peak_gpu_mem_mib: u64,
    pub merged_weights_file: String,
    pub merged_weights_bytes: u64,
    pub merged_weights_sha256: String,
    pub tensor_count: usize,
    pub wall_seconds: f64,
}

pub struct SingleRec {
    pub pos_ids: Vec<u32>,
    pub pos_start: usize,
    pub negs: Vec<(Vec<u32>, usize)>,
}

pub struct RepairRec {
    pub variants: Vec<(Vec<u32>, usize, Vec<u32>, usize)>,
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

pub fn query_gpu_info() -> (String, String, u64) {
    let Ok(out) = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,driver_version,memory.used",
            "--format=csv,noheader,nounits",
        ])
        .output()
    else {
        return ("cpu".into(), "none".into(), 0);
    };
    if !out.status.success() {
        return ("cpu".into(), "none".into(), 0);
    }
    let line = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() >= 3 {
        let mem = parts[2].parse::<u64>().unwrap_or(0);
        (parts[0].to_string(), parts[1].to_string(), mem)
    } else {
        ("unknown".into(), "unknown".into(), 0)
    }
}

pub fn encode_chat_turn(
    tok: &Tokenizer,
    prefix_msgs: &[(&str, &str)],
    reply: &str,
) -> Result<(Vec<u32>, usize)> {
    let mut prefix = String::new();
    for (role, content) in prefix_msgs {
        prefix.push_str("<|im_start|>");
        prefix.push_str(role);
        prefix.push('\n');
        prefix.push_str(content);
        prefix.push_str("<|im_end|>\n");
    }
    prefix.push_str("<|im_start|>assistant\n");
    let p_enc = tok
        .encode(prefix.as_str(), true)
        .map_err(|e| anyhow::anyhow!("tokenizer prefix encode failed: {e}"))?;
    let r_enc = tok
        .encode(reply, false)
        .map_err(|e| anyhow::anyhow!("tokenizer reply encode failed: {e}"))?;
    let mut ids = p_enc.get_ids().to_vec();
    let resp_start = ids.len();
    ids.extend_from_slice(r_enc.get_ids());
    ids.push(QWEN_EOS_TOKEN_ID);
    Ok((ids, resp_start))
}

pub fn margin_loss_and_weight(s_pos: f64, s_neg: f64, beta: f64, gamma: f64) -> (f64, f64) {
    let z = beta * (s_pos - s_neg - gamma);
    let neg_z = -z;
    let m = neg_z.max(0.0);
    let softplus = m + ((neg_z - m).exp() + (-m).exp()).ln();
    let p_err = if z >= 0.0 {
        let e = (-z).exp();
        e / (1.0 + e)
    } else {
        1.0 / (1.0 + z.exp())
    };
    (softplus, p_err)
}

pub fn build_records(
    ds: &FlywheelDataset,
    tok: &Tokenizer,
    max_seq_cap: usize,
) -> Result<(Vec<SingleRec>, Vec<RepairRec>, usize)> {
    let sys = ds.system_prompt.as_str();
    let mut pairs_by_cid: BTreeMap<&str, Vec<&ContrastivePair>> = BTreeMap::new();
    let mut repairs_by_cid: BTreeMap<&str, Vec<&ContrastivePair>> = BTreeMap::new();
    for p in &ds.contrastive_pairs {
        pairs_by_cid.entry(p.cluster_id.as_str()).or_default().push(p);
        if p.is_gate_repair && p.repair_user_prompt.is_some() {
            repairs_by_cid.entry(p.cluster_id.as_str()).or_default().push(p);
        }
    }
    let mut max_len = 0usize;
    let mut singles = Vec::with_capacity(ds.accept_examples.len());
    for ex in &ds.accept_examples {
        let pre = [("system", sys), ("user", ex.user_prompt.as_str())];
        let (pos_ids, pos_start) = encode_chat_turn(tok, &pre, &ex.target_json)?;
        if pos_ids.len() > max_seq_cap {
            continue;
        }
        max_len = max_len.max(pos_ids.len());
        let mut negs = Vec::new();
        if let Some(plist) = pairs_by_cid.get(ex.cluster_id.as_str()) {
            for p in plist {
                let (n_ids, n_start) = encode_chat_turn(tok, &pre, &p.rejected_json)?;
                if n_ids.len() <= max_seq_cap {
                    max_len = max_len.max(n_ids.len());
                    negs.push((n_ids, n_start));
                }
            }
        }
        singles.push(SingleRec { pos_ids, pos_start, negs });
    }
    let mut repairs = Vec::with_capacity(repairs_by_cid.len());
    for (_, plist) in repairs_by_cid {
        let mut variants = Vec::new();
        for p in plist {
            let Some(rep_prompt) = p.repair_user_prompt.as_deref() else {
                continue;
            };
            let pre = [
                ("system", sys),
                ("user", p.user_prompt.as_str()),
                ("assistant", p.rejected_json.as_str()),
                ("user", rep_prompt),
            ];
            let (p_ids, p_start) = encode_chat_turn(tok, &pre, &p.target_json)?;
            let (n_ids, n_start) = encode_chat_turn(tok, &pre, &p.rejected_json)?;
            if p_ids.len() <= max_seq_cap && n_ids.len() <= max_seq_cap {
                max_len = max_len.max(p_ids.len()).max(n_ids.len());
                variants.push((p_ids, p_start, n_ids, n_start));
            }
        }
        if !variants.is_empty() {
            repairs.push(RepairRec { variants });
        }
    }
    Ok((singles, repairs, max_len))
}

#[derive(Clone, Debug)]
pub struct Rng64(u64);

impl Rng64 {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn next_f32_uniform(&mut self, bound: f32) -> f32 {
        let u = (self.next_u64() >> 40) as f32 / ((1u64 << 24) as f32);
        (2.0 * u - 1.0) * bound
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}
