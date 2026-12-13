//! Structural post-reduction feature extractor, linear ranker (`S-linear`), and `S-sham` control.

use std::collections::BTreeMap;
use std::time::Instant;

use leonardo_verify::problem::OriginalConstraint;
use leonardo_verify::reducer::ReducedProblem;

use crate::x34_arms::{TrialRecord, outcome_to_record, solve_reduced_and_verify};
use crate::x34_gen::{NUM_CHOICES, X34Cluster};

/// Extract 6 structural features per legal choice `k` directly from `reduced` and `problem`
/// at the post-reduction menu boundary, measuring real CPU feature-extraction overhead.
pub fn extract_menu_features(
    cluster: &X34Cluster,
    reduced: &ReducedProblem,
) -> [[f64; 6]; NUM_CHOICES] {
    let mut cap = 1.0f64;
    let mut var_cost: BTreeMap<u32, i64> = BTreeMap::new();
    for c in &cluster.problem.constraints {
        if let OriginalConstraint::ResourceCap { terms, max_cap } = c {
            cap = (*max_cap).max(1) as f64;
            for &(lit, w) in terms {
                if lit > 0 {
                    *var_cost.entry(lit.unsigned_abs()).or_default() += w;
                }
            }
        }
    }

    let mut pos_deg = vec![0usize; reduced.total_vars + 1];
    let mut neg_deg = vec![0usize; reduced.total_vars + 1];
    let mut choice_clauses = [0usize; NUM_CHOICES];
    let mut choice_len_sum = [0usize; NUM_CHOICES];
    let mut choice_vars_touched = [0usize; NUM_CHOICES];

    for clause in &reduced.residual_clauses {
        for &lit in clause {
            let v = lit.unsigned_abs() as usize;
            if v < pos_deg.len() {
                if lit > 0 {
                    pos_deg[v] += 1;
                } else {
                    neg_deg[v] += 1;
                }
            }
        }
        for (k, &cv) in cluster.choice_vars.iter().enumerate() {
            let neg_cv = -i32::try_from(cv).unwrap();
            if clause.contains(&neg_cv) {
                choice_clauses[k] += 1;
                choice_len_sum[k] += clause.len();
                choice_vars_touched[k] += clause.len().saturating_sub(1);
            }
        }
    }

    let mut out = [[0.0f64; 6]; NUM_CHOICES];
    for (k, &cv) in cluster.choice_vars.iter().enumerate() {
        let rc = var_cost.get(&cv).copied().unwrap_or(cluster.root_costs[k]) as f64;
        let cost_ratio = rc / cap;
        let cls = choice_clauses[k] as f64;
        let avg_len = if choice_clauses[k] > 0 {
            (choice_len_sum[k] as f64) / cls
        } else {
            0.0
        };
        let deg_idx = cv as usize;
        let pos = pos_deg.get(deg_idx).copied().unwrap_or(0) as f64;
        let neg = neg_deg.get(deg_idx).copied().unwrap_or(0) as f64;
        let norm_cls = (cls / 120.0).min(2.0);
        let fanout = ((choice_vars_touched[k] as f64) / 200.0).min(2.0);
        let polarity_balance = (pos + 1.0) / (pos + neg + 2.0);
        let slack = 1.0 - cost_ratio - 0.35 * norm_cls;
        out[k] = [cost_ratio, norm_cls, avg_len / 4.0, fanout, slack, polarity_balance];
    }
    out
}

/// Evaluate a linear ranker weights vector `[f64; 6]` (either `S-linear` or permuted `S-sham`).
pub fn run_linear_policy(
    arm_name: &str,
    cluster: &X34Cluster,
    weights: &[f64; 6],
    sham_seed: Option<u64>,
    deadline_ms: u64,
) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + std::time::Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = leonardo_verify::reducer::reduce_cnf(lowered.total_vars, &lowered.clauses);

    let f0 = Instant::now();
    let feats = extract_menu_features(cluster, &reduced);
    let mut scores: Vec<(usize, f64)> = (0..NUM_CHOICES)
        .map(|k| {
            let s: f64 = feats[k].iter().zip(weights.iter()).map(|(x, w)| x * w).sum();
            (k, s)
        })
        .collect();
    if let Some(seed) = sham_seed {
        let shift = usize::try_from(
            (seed ^ (cluster.cluster_id as u64 + 1)) % (NUM_CHOICES as u64 - 1),
        )
        .unwrap()
            + 1;
        let orig_scores: Vec<f64> = scores.iter().map(|(_, s)| *s).collect();
        for k in 0..NUM_CHOICES {
            scores[k].1 = orig_scores[(k + shift) % NUM_CHOICES];
        }
    }
    let chosen = scores
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|(k, _)| k)
        .unwrap_or(0);
    let overhead_ms = f0.elapsed().as_secs_f64() * 1000.0;

    let out = solve_reduced_and_verify(cluster, &reduced, Some(chosen), dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record(arm_name, out, elapsed_ms, overhead_ms)
}

/// Fit lightweight L2-regularized linear ranker weights on the separate 64 train clusters.
pub fn fit_linear_weights(train: &[X34Cluster], deadline_ms: u64) -> [f64; 6] {
    let mut w = [0.0f64; 6];
    let mut xs: Vec<[f64; 6]> = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    for cluster in train {
        let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
        let reduced = leonardo_verify::reducer::reduce_cnf(lowered.total_vars, &lowered.clauses);
        let feats = extract_menu_features(cluster, &reduced);
        for (k, feat) in feats.iter().enumerate() {
            let (rec, _) = crate::x34_arms::run_menu_choice(cluster, k, deadline_ms);
            let y = if rec.certified {
                1.0 - (rec.elapsed_ms / (deadline_ms as f64)).min(0.95) * 0.5
            } else {
                0.0
            };
            xs.push(*feat);
            ys.push(y);
        }
    }
    let lr = 0.05;
    let l2 = 1e-3;
    for _ in 0..250 {
        let mut grad = [0.0f64; 6];
        for (x, &y) in xs.iter().zip(ys.iter()) {
            let pred: f64 = x.iter().zip(w.iter()).map(|(a, b)| a * b).sum();
            let err = pred - y;
            for j in 0..6 {
                grad[j] += err * x[j];
            }
        }
        let n = xs.len().max(1) as f64;
        for j in 0..6 {
            w[j] -= lr * (grad[j] / n + l2 * w[j]);
        }
    }
    w
}
