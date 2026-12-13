//! ChatML tokenization, contrastive margin loss math, and training record assembly.

use std::collections::BTreeMap;

use anyhow::Result;
use leonardo_lexical::flywheel::TrainFlywheelDataset;
use serde::{Deserialize, Serialize};
use tokenizers::Tokenizer;

pub const QWEN_EOS_TOKEN_ID: u32 = 151_645;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EpochMetric {
    pub epoch: usize,
    pub examples: usize,
    pub mean_sft_loss: f64,
    pub mean_margin_loss: f64,
    pub contrastive_pair_acc: f64,
    pub elapsed_s: f64,
    pub peak_dmem_mib: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrainReceipt {
    pub schema: String,
    pub backend: String,
    pub base_model_dir: String,
    pub base_weights_sha256: String,
    pub train_flywheel_path: String,
    pub train_flywheel_sha256: String,
    pub lora_layer_range: String,
    pub lora_r: usize,
    pub lora_alpha: f64,
    pub trainable_params: usize,
    pub merged_linear_count: usize,
    pub epochs: usize,
    pub grad_accum: usize,
    pub total_optimizer_steps: usize,
    pub epoch_logs: Vec<EpochMetric>,
    pub peak_dmem_bytes: u64,
    pub peak_dmem_mib: f64,
    pub final_dmem_bytes: u64,
    pub merged_dir: String,
    pub merged_weights_file: String,
    pub merged_weights_bytes: u64,
    pub merged_weights_sha256: String,
    pub tensor_count: usize,
    pub wall_seconds: f64,
}

pub(crate) struct SingleRec {
    pub pos_ids: Vec<u32>,
    pub pos_start: usize,
    pub negs: Vec<(Vec<u32>, usize)>,
}

pub(crate) struct RepairRec {
    pub variants: Vec<(Vec<u32>, usize, Vec<u32>, usize)>,
}

/// Format Qwen2 ChatML prompt + assistant reply and return `(full_ids, resp_start)`.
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

/// Numerically stable `-log(sigmoid(z)) = softplus(-z)` and its derivative `p_err = sigmoid(-z)`.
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

pub(crate) fn build_records(
    ds: &TrainFlywheelDataset,
    tok: &Tokenizer,
) -> Result<(Vec<SingleRec>, Vec<RepairRec>, usize)> {
    let sys = ds.system_prompt.as_str();
    let mut pairs_by_cid: BTreeMap<&str, Vec<&_>> = BTreeMap::new();
    let mut repairs_by_cid: BTreeMap<&str, Vec<&_>> = BTreeMap::new();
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
        max_len = max_len.max(pos_ids.len());
        let mut negs = Vec::new();
        if let Some(plist) = pairs_by_cid.get(ex.cluster_id.as_str()) {
            for p in plist {
                let (n_ids, n_start) = encode_chat_turn(tok, &pre, &p.rejected_json)?;
                max_len = max_len.max(n_ids.len());
                negs.push((n_ids, n_start));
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
            max_len = max_len.max(p_ids.len()).max(n_ids.len());
            variants.push((p_ids, p_start, n_ids, n_start));
        }
        if !variants.is_empty() {
            repairs.push(RepairRec { variants });
        }
    }
    Ok((singles, repairs, max_len))
}
