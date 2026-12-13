//! Solver-policy rankers: deterministic `H-bcp`, learned `R-linear`, `R-gnn-mlp`, and `R-sham`.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

use crate::dataset::NUM_CHOICES;
use crate::features::{FEATURE_DIM, FeatureScaler};

pub const HIDDEN_DIM: usize = 16;

/// Deterministic non-learned BCP heuristic (`H-bcp`):
/// conflict avoidance + max propagation & clause satisfaction - immediate cost.
pub fn score_h_bcp(feats: &[[f64; FEATURE_DIM]; NUM_CHOICES]) -> [f64; NUM_CHOICES] {
    let mut scores = [0.0f64; NUM_CHOICES];
    for k in 0..NUM_CHOICES {
        let cost_ratio = feats[k][0];
        let bcp_conflict = feats[k][12];
        let bcp_unit_props = feats[k][13];
        let bcp_sat_ratio = feats[k][14];
        scores[k] = -1000.0 * bcp_conflict + bcp_unit_props + bcp_sat_ratio - cost_ratio;
    }
    scores
}

/// L2-regularized pairwise-ranking linear model (`R-linear`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LinearRanker {
    pub model_kind: String,
    pub feature_dim: usize,
    pub l2: f64,
    pub lr: f64,
    pub epochs: usize,
    pub scaler: FeatureScaler,
    pub weights: [f64; FEATURE_DIM],
    pub train_loss_final: f64,
}

impl LinearRanker {
    pub fn score_one(&self, raw: &[f64; FEATURE_DIM]) -> f64 {
        let x = self.scaler.transform(raw);
        let mut s = 0.0f64;
        for j in 0..FEATURE_DIM {
            s += x[j] * self.weights[j];
        }
        s
    }

    pub fn score_all(&self, feats: &[[f64; FEATURE_DIM]; NUM_CHOICES]) -> [f64; NUM_CHOICES] {
        let mut out = [0.0f64; NUM_CHOICES];
        for k in 0..NUM_CHOICES {
            out[k] = self.score_one(&feats[k]);
        }
        out
    }
}

/// Pure-Rust 2-layer message-passing / MLP ranker (`R-gnn-mlp`):
/// 2-hop bipartite + BCP embedding (`FEATURE_DIM`) -> `Linear(16, 16) + ReLU` -> `Linear(16, 1)`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GnnMlpRanker {
    pub model_kind: String,
    pub feature_dim: usize,
    pub hidden_dim: usize,
    pub l2: f64,
    pub lr: f64,
    pub epochs: usize,
    pub init_seed: u64,
    pub scaler: FeatureScaler,
    pub w1: [[f64; FEATURE_DIM]; HIDDEN_DIM],
    pub b1: [f64; HIDDEN_DIM],
    pub w2: [f64; HIDDEN_DIM],
    pub b2: f64,
    pub train_loss_final: f64,
}

impl GnnMlpRanker {
    pub fn forward_scaled(&self, x: &[f64; FEATURE_DIM]) -> (f64, [f64; HIDDEN_DIM], [f64; HIDDEN_DIM]) {
        let mut pre = [0.0f64; HIDDEN_DIM];
        let mut act = [0.0f64; HIDDEN_DIM];
        for h in 0..HIDDEN_DIM {
            let mut sum = self.b1[h];
            for j in 0..FEATURE_DIM {
                sum += self.w1[h][j] * x[j];
            }
            pre[h] = sum;
            act[h] = if sum > 0.0 { sum } else { 0.0 };
        }
        let mut logit = self.b2;
        for h in 0..HIDDEN_DIM {
            logit += self.w2[h] * act[h];
        }
        (logit, pre, act)
    }

    pub fn score_one(&self, raw: &[f64; FEATURE_DIM]) -> f64 {
        let x = self.scaler.transform(raw);
        self.forward_scaled(&x).0
    }

    pub fn score_all(&self, feats: &[[f64; FEATURE_DIM]; NUM_CHOICES]) -> [f64; NUM_CHOICES] {
        let mut out = [0.0f64; NUM_CHOICES];
        for k in 0..NUM_CHOICES {
            out[k] = self.score_one(&feats[k]);
        }
        out
    }
}

/// Deterministic non-identity cyclic permutation for `R-sham` equal-cost sham control.
pub fn apply_sham_permutation(
    scores: &[f64; NUM_CHOICES],
    sham_seed: u64,
    cluster_id: usize,
) -> [f64; NUM_CHOICES] {
    let shift = usize::try_from((sham_seed ^ (cluster_id as u64 + 1)) % (NUM_CHOICES as u64 - 1))
        .expect("shift fits usize")
        + 1;
    let mut out = [0.0f64; NUM_CHOICES];
    for k in 0..NUM_CHOICES {
        out[k] = scores[(k + shift) % NUM_CHOICES];
    }
    out
}

/// Select argmax choice index with deterministic lowest-index tie-break.
pub fn select_best_choice(scores: &[f64; NUM_CHOICES]) -> usize {
    let mut best_idx = 0usize;
    let mut best_val = scores[0];
    for (k, &val) in scores.iter().enumerate().skip(1) {
        if val > best_val {
            best_val = val;
            best_idx = k;
        }
    }
    best_idx
}
