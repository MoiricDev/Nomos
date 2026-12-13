//! Deterministic pairwise Bradley-Terry training for `R-linear` and `R-gnn-mlp` strictly on `train`.
#![forbid(unsafe_code)]

use leonardo_verify::reducer::reduce_cnf;
use serde::{Deserialize, Serialize};

use crate::arms::run_menu_choice_raw;
use crate::dataset::{NUM_CHOICES, X38Cluster};
use crate::features::{FEATURE_DIM, FeatureScaler, extract_choice_features};
use crate::models::{GnnMlpRanker, HIDDEN_DIM, LinearRanker};

pub const TRAIN_LABEL_CUTOFF_MS: u64 = 1_000;
pub const PAIR_MARGIN_THRESHOLD: f64 = 0.15;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrainExample {
    pub cluster_id: usize,
    pub stratum: String,
    pub features: [[f64; FEATURE_DIM]; NUM_CHOICES],
    pub utilities: [f64; NUM_CHOICES],
    pub elapsed_ms: [f64; NUM_CHOICES],
    pub certified: [bool; NUM_CHOICES],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrainLabelSummary {
    pub n_clusters: usize,
    pub label_cutoff_ms: u64,
    pub total_pairs: usize,
    pub certified_250_choices: usize,
    pub certified_500_choices: usize,
    pub soundness_regressions: usize,
}

/// Convert a choice's certification outcome and elapsed latency into a subsecond ranking utility.
pub fn choice_utility(certified: bool, elapsed_ms: f64) -> f64 {
    if !certified {
        return 0.0;
    }
    if elapsed_ms <= 250.0 {
        2.0 + (1.0 - (elapsed_ms / 250.0).clamp(0.0, 1.0))
    } else if elapsed_ms <= 500.0 {
        1.0 + (1.0 - (elapsed_ms / 500.0).clamp(0.0, 1.0))
    } else if elapsed_ms <= 1_000.0 {
        0.2 * (1.0 - (elapsed_ms / 1_000.0).clamp(0.0, 1.0))
    } else {
        0.0
    }
}

/// Collect oracle choice features and subsecond utility labels strictly on `train`.
pub fn collect_train_examples(
    train: &[X38Cluster],
    label_cutoff_ms: u64,
) -> (Vec<TrainExample>, TrainLabelSummary) {
    let mut examples = Vec::with_capacity(train.len());
    let mut total_pairs = 0usize;
    let mut certified_250_choices = 0usize;
    let mut certified_500_choices = 0usize;
    let mut soundness_regressions = 0usize;

    for cluster in train {
        let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
        let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);
        let features = extract_choice_features(cluster, &reduced);
        let mut utilities = [0.0f64; NUM_CHOICES];
        let mut elapsed_ms = [0.0f64; NUM_CHOICES];
        let mut certified = [false; NUM_CHOICES];

        for k in 0..NUM_CHOICES {
            let rec = run_menu_choice_raw(cluster, k, label_cutoff_ms);
            if rec.outcome_tag.starts_with("refuted") || rec.outcome_tag.starts_with("error") {
                soundness_regressions += 1;
            }
            certified[k] = rec.certified;
            elapsed_ms[k] = rec.elapsed_ms;
            utilities[k] = choice_utility(rec.certified, rec.elapsed_ms);
            if rec.certified && rec.elapsed_ms <= 250.0 {
                certified_250_choices += 1;
            }
            if rec.certified && rec.elapsed_ms <= 500.0 {
                certified_500_choices += 1;
            }
        }

        for a in 0..NUM_CHOICES {
            for b in 0..NUM_CHOICES {
                if utilities[a] - utilities[b] > PAIR_MARGIN_THRESHOLD {
                    total_pairs += 1;
                }
            }
        }
        examples.push(TrainExample {
            cluster_id: cluster.cluster_id,
            stratum: cluster.stratum.as_str().into(),
            features,
            utilities,
            elapsed_ms,
            certified,
        });
    }

    let summary = TrainLabelSummary {
        n_clusters: train.len(),
        label_cutoff_ms,
        total_pairs,
        certified_250_choices,
        certified_500_choices,
        soundness_regressions,
    };
    (examples, summary)
}

struct RankedPair {
    x_pos: [f64; FEATURE_DIM],
    x_neg: [f64; FEATURE_DIM],
    weight: f64,
}

fn build_scaler_and_pairs(examples: &[TrainExample]) -> (FeatureScaler, Vec<RankedPair>) {
    let mut rows = Vec::with_capacity(examples.len() * NUM_CHOICES);
    for ex in examples {
        for feat in &ex.features {
            rows.push(*feat);
        }
    }
    let scaler = FeatureScaler::fit(&rows);
    let mut pairs = Vec::new();
    for ex in examples {
        let mut scaled = [[0.0f64; FEATURE_DIM]; NUM_CHOICES];
        for k in 0..NUM_CHOICES {
            scaled[k] = scaler.transform(&ex.features[k]);
        }
        for a in 0..NUM_CHOICES {
            for b in 0..NUM_CHOICES {
                let diff = ex.utilities[a] - ex.utilities[b];
                if diff > PAIR_MARGIN_THRESHOLD {
                    pairs.push(RankedPair {
                        x_pos: scaled[a],
                        x_neg: scaled[b],
                        weight: diff.min(2.0),
                    });
                }
            }
        }
    }
    (scaler, pairs)
}

fn softplus_neg(d: f64) -> f64 {
    if d > 30.0 {
        (-d).exp()
    } else if d < -30.0 {
        -d
    } else {
        (1.0 + (-d).exp()).ln()
    }
}

fn sigmoid_neg(d: f64) -> f64 {
    if d >= 0.0 {
        let z = (-d).exp();
        z / (1.0 + z)
    } else {
        let z = d.exp();
        1.0 / (1.0 + z)
    }
}

/// Train `R-linear` with deterministic batch gradient descent on pairwise Bradley-Terry + L2 loss.
pub fn fit_linear_ranker(
    examples: &[TrainExample],
    l2: f64,
    lr: f64,
    epochs: usize,
) -> LinearRanker {
    let (scaler, pairs) = build_scaler_and_pairs(examples);
    let mut weights = [0.0f64; FEATURE_DIM];
    let total_w = pairs.iter().map(|p| p.weight).sum::<f64>().max(1.0);
    let mut final_loss = 0.0f64;

    for _ in 0..epochs {
        let mut grad = [0.0f64; FEATURE_DIM];
        let mut loss = 0.0f64;
        for p in &pairs {
            let mut d = 0.0f64;
            for j in 0..FEATURE_DIM {
                d += weights[j] * (p.x_pos[j] - p.x_neg[j]);
            }
            loss += p.weight * softplus_neg(d);
            let coeff = -p.weight * sigmoid_neg(d) / total_w;
            for j in 0..FEATURE_DIM {
                grad[j] += coeff * (p.x_pos[j] - p.x_neg[j]);
            }
        }
        let mut reg = 0.0f64;
        for j in 0..FEATURE_DIM {
            reg += 0.5 * l2 * weights[j] * weights[j];
            weights[j] -= lr * (grad[j] + l2 * weights[j]);
        }
        final_loss = loss / total_w + reg;
    }

    LinearRanker {
        model_kind: "R-linear".into(),
        feature_dim: FEATURE_DIM,
        l2,
        lr,
        epochs,
        scaler,
        weights,
        train_loss_final: final_loss,
    }
}

/// Compute exact pairwise Bradley-Terry + L2 loss and analytic gradients for `GnnMlpRanker`.
pub fn gnn_mlp_loss_and_grads(
    model: &GnnMlpRanker,
    examples: &[TrainExample],
) -> (f64, [[f64; FEATURE_DIM]; HIDDEN_DIM], [f64; HIDDEN_DIM], [f64; HIDDEN_DIM]) {
    let mut pairs = Vec::new();
    for ex in examples {
        let mut scaled = [[0.0f64; FEATURE_DIM]; NUM_CHOICES];
        for k in 0..NUM_CHOICES {
            scaled[k] = model.scaler.transform(&ex.features[k]);
        }
        for a in 0..NUM_CHOICES {
            for b in 0..NUM_CHOICES {
                let diff = ex.utilities[a] - ex.utilities[b];
                if diff > PAIR_MARGIN_THRESHOLD {
                    pairs.push(RankedPair {
                        x_pos: scaled[a],
                        x_neg: scaled[b],
                        weight: diff.min(2.0),
                    });
                }
            }
        }
    }
    let total_w = pairs.iter().map(|p| p.weight).sum::<f64>().max(1.0);
    let mut gw1 = [[0.0f64; FEATURE_DIM]; HIDDEN_DIM];
    let mut gb1 = [0.0f64; HIDDEN_DIM];
    let mut gw2 = [0.0f64; HIDDEN_DIM];
    let mut loss = 0.0f64;

    for p in &pairs {
        let (sp, pre_p, act_p) = model.forward_scaled(&p.x_pos);
        let (sn, pre_n, act_n) = model.forward_scaled(&p.x_neg);
        let d = sp - sn;
        loss += p.weight * softplus_neg(d);
        let coeff = -p.weight * sigmoid_neg(d) / total_w;
        for h in 0..HIDDEN_DIM {
            gw2[h] += coeff * (act_p[h] - act_n[h]);
            let dp = if pre_p[h] > 0.0 { coeff * model.w2[h] } else { 0.0 };
            let dn = if pre_n[h] > 0.0 { -coeff * model.w2[h] } else { 0.0 };
            gb1[h] += dp + dn;
            for j in 0..FEATURE_DIM {
                gw1[h][j] += dp * p.x_pos[j] + dn * p.x_neg[j];
            }
        }
    }

    let mut reg = 0.0f64;
    for h in 0..HIDDEN_DIM {
        reg += 0.5 * model.l2 * model.w2[h] * model.w2[h];
        gw2[h] += model.l2 * model.w2[h];
        for j in 0..FEATURE_DIM {
            reg += 0.5 * model.l2 * model.w1[h][j] * model.w1[h][j];
            gw1[h][j] += model.l2 * model.w1[h][j];
        }
    }
    (loss / total_w + reg, gw1, gb1, gw2)
}

/// Train `R-gnn-mlp` with deterministic seeded Xavier init, exact backprop, and L2 weight decay.
pub fn fit_gnn_mlp_ranker(
    examples: &[TrainExample],
    l2: f64,
    lr: f64,
    epochs: usize,
    init_seed: u64,
) -> GnnMlpRanker {
    let (scaler, _) = build_scaler_and_pairs(examples);
    let mut state = init_seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut next_u = || -> f64 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let bits = (state ^ (state >> 32)) >> 11;
        (bits as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0
    };
    let scale1 = (2.0 / (FEATURE_DIM as f64)).sqrt() * 0.5;
    let scale2 = (1.0 / (HIDDEN_DIM as f64)).sqrt() * 0.5;

    let mut w1 = [[0.0f64; FEATURE_DIM]; HIDDEN_DIM];
    let b1 = [0.0f64; HIDDEN_DIM];
    let mut w2 = [0.0f64; HIDDEN_DIM];
    for h in 0..HIDDEN_DIM {
        for slot in &mut w1[h] {
            *slot = next_u() * scale1;
        }
        w2[h] = next_u() * scale2;
    }

    let mut model = GnnMlpRanker {
        model_kind: "R-gnn-mlp".into(),
        feature_dim: FEATURE_DIM,
        hidden_dim: HIDDEN_DIM,
        l2,
        lr,
        epochs,
        init_seed,
        scaler,
        w1,
        b1,
        w2,
        b2: 0.0,
        train_loss_final: 0.0,
    };

    for _ in 0..epochs {
        let (loss, gw1, gb1, gw2) = gnn_mlp_loss_and_grads(&model, examples);
        model.train_loss_final = loss;
        for h in 0..HIDDEN_DIM {
            model.w2[h] -= lr * gw2[h];
            model.b1[h] -= lr * gb1[h];
            for j in 0..FEATURE_DIM {
                model.w1[h][j] -= lr * gw1[h][j];
            }
        }
    }
    model
}
