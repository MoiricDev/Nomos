//! 2-hop bipartite variable-clause graph + 1-step BCP lookahead feature extractor.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use leonardo_verify::problem::OriginalConstraint;
use leonardo_verify::reducer::ReducedProblem;
use serde::{Deserialize, Serialize};

use crate::bcp::CnfIndex;
use crate::dataset::{NUM_CHOICES, X38Cluster};

pub const FEATURE_DIM: usize = 16;

pub const FEATURE_NAMES: [&str; FEATURE_DIM] = [
    "cost_ratio",
    "residual_degree",
    "neg_clause_count_norm",
    "polarity_balance",
    "hop1_clause_avg_len",
    "hop1_binary_ratio",
    "hop1_ternary_ratio",
    "hop1_long_ratio",
    "hop1_horn_ratio",
    "hop1_neighbor_polarity",
    "hop2_neighbor_clause_density",
    "hop2_neighbor_horn_density",
    "bcp_conflict_detected",
    "bcp_unit_props_norm",
    "bcp_satisfied_clauses_ratio",
    "bcp_residual_binary_delta",
];

/// Feature standardization parameters fitted exclusively on `train`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FeatureScaler {
    pub mean: [f64; FEATURE_DIM],
    pub std: [f64; FEATURE_DIM],
}

impl FeatureScaler {
    pub fn fit(rows: &[[f64; FEATURE_DIM]]) -> Self {
        let mut mean = [0.0f64; FEATURE_DIM];
        let mut std = [1.0f64; FEATURE_DIM];
        if rows.is_empty() {
            return Self { mean, std };
        }
        let n = rows.len() as f64;
        for row in rows {
            for (j, &val) in row.iter().enumerate() {
                mean[j] += val / n;
            }
        }
        let mut var = [0.0f64; FEATURE_DIM];
        for row in rows {
            for (j, &val) in row.iter().enumerate() {
                let d = val - mean[j];
                var[j] += (d * d) / n;
            }
        }
        for j in 0..FEATURE_DIM {
            let s = var[j].sqrt();
            std[j] = if s < 1e-6 { 1.0 } else { s };
        }
        Self { mean, std }
    }

    pub fn transform(&self, raw: &[f64; FEATURE_DIM]) -> [f64; FEATURE_DIM] {
        let mut out = [0.0f64; FEATURE_DIM];
        for j in 0..FEATURE_DIM {
            out[j] = ((raw[j] - self.mean[j]) / self.std[j]).clamp(-8.0, 8.0);
        }
        out
    }
}

/// Extract 16-dimensional 2-hop bipartite + 1-step BCP features for all 6 legal choices.
pub fn extract_choice_features(
    cluster: &X38Cluster,
    reduced: &ReducedProblem,
) -> [[f64; FEATURE_DIM]; NUM_CHOICES] {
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

    let index = CnfIndex::build(reduced);
    let n_vars = index.num_vars;

    // Precompute per-variable degree and Horn-clause incidence for O(1) 2-hop graph aggregation.
    let mut var_deg = vec![0usize; n_vars + 1];
    let mut var_horn_deg = vec![0usize; n_vars + 1];
    for v in 1..=n_vars {
        let pd = index.pos_occ[v].len();
        let nd = index.neg_occ[v].len();
        var_deg[v] = pd + nd;
        let mut h = 0usize;
        for &ci in &index.pos_occ[v] {
            if index.clause_horn[ci] {
                h += 1;
            }
        }
        for &ci in &index.neg_occ[v] {
            if index.clause_horn[ci] {
                h += 1;
            }
        }
        var_horn_deg[v] = h;
    }

    let mut out = [[0.0f64; FEATURE_DIM]; NUM_CHOICES];
    let mut seen_mark = vec![0u8; n_vars + 1];

    for (k, &cv) in cluster.choice_vars.iter().enumerate() {
        let v_idx = cv as usize;
        let rc = var_cost.get(&cv).copied().unwrap_or(cluster.root_costs[k]) as f64;
        let cost_ratio = rc / cap;

        let pos_d = if v_idx <= n_vars { index.pos_occ[v_idx].len() } else { 0 };
        let neg_d = if v_idx <= n_vars { index.neg_occ[v_idx].len() } else { 0 };
        let residual_degree = (((pos_d + neg_d) as f64) / 100.0).min(4.0);
        let neg_clause_count_norm = ((neg_d as f64) / 100.0).min(4.0);
        let polarity_balance = (pos_d as f64 + 1.0) / ((pos_d + neg_d) as f64 + 2.0);

        let mut len_sum = 0usize;
        let mut bin_cnt = 0usize;
        let mut tern_cnt = 0usize;
        let mut long_cnt = 0usize;
        let mut horn_cnt = 0usize;
        let mut rem_pos = 0usize;
        let mut rem_tot = 0usize;
        let mut hop2_deg_sum = 0.0f64;
        let mut hop2_horn_sum = 0.0f64;
        let mut hop2_nodes = 0usize;
        let mark = u8::try_from(k + 1).unwrap();

        if v_idx <= n_vars {
            let guard_neg = -i32::try_from(cv).expect("choice var fits i32");
            for &ci in &index.neg_occ[v_idx] {
                let clause = &index.clauses[ci];
                let clen = clause.len();
                len_sum += clen;
                if clen <= 3 {
                    bin_cnt += 1;
                } else if clen == 4 {
                    tern_cnt += 1;
                } else {
                    long_cnt += 1;
                }
                let mut pos_rem_in_clause = 0usize;
                for &lit in clause {
                    if lit == guard_neg {
                        continue;
                    }
                    rem_tot += 1;
                    if lit > 0 {
                        rem_pos += 1;
                        pos_rem_in_clause += 1;
                    }
                    let u = lit.unsigned_abs() as usize;
                    if u <= n_vars && seen_mark[u] != mark {
                        seen_mark[u] = mark;
                        let ud = var_deg[u];
                        hop2_deg_sum += ud as f64;
                        if ud > 0 {
                            hop2_horn_sum += (var_horn_deg[u] as f64) / (ud as f64);
                        }
                        hop2_nodes += 1;
                    }
                }
                if pos_rem_in_clause <= 1 {
                    horn_cnt += 1;
                }
            }
        }

        let nd_f = neg_d.max(1) as f64;
        let hop1_clause_avg_len = if neg_d > 0 { (len_sum as f64) / (nd_f * 8.0) } else { 0.0 };
        let hop1_binary_ratio = if neg_d > 0 { (bin_cnt as f64) / nd_f } else { 0.0 };
        let hop1_ternary_ratio = if neg_d > 0 { (tern_cnt as f64) / nd_f } else { 0.0 };
        let hop1_long_ratio = if neg_d > 0 { (long_cnt as f64) / nd_f } else { 0.0 };
        let hop1_horn_ratio = if neg_d > 0 { (horn_cnt as f64) / nd_f } else { 0.0 };
        let hop1_neighbor_polarity =
            if rem_tot > 0 { (rem_pos as f64) / (rem_tot as f64) } else { 0.5 };
        let hop2_neighbor_clause_density = if hop2_nodes > 0 {
            ((hop2_deg_sum / (hop2_nodes as f64)) / 20.0).min(4.0)
        } else {
            0.0
        };
        let hop2_neighbor_horn_density =
            if hop2_nodes > 0 { hop2_horn_sum / (hop2_nodes as f64) } else { 0.0 };

        let bcp = index.probe_choice(reduced, cv);
        let bcp_conflict_detected = if bcp.conflict_detected { 1.0 } else { 0.0 };
        let bcp_unit_props_norm = ((bcp.unit_props_count as f64) / 32.0).min(4.0);

        out[k] = [
            cost_ratio,
            residual_degree,
            neg_clause_count_norm,
            polarity_balance,
            hop1_clause_avg_len,
            hop1_binary_ratio,
            hop1_ternary_ratio,
            hop1_long_ratio,
            hop1_horn_ratio,
            hop1_neighbor_polarity,
            hop2_neighbor_clause_density,
            hop2_neighbor_horn_density,
            bcp_conflict_detected,
            bcp_unit_props_norm,
            bcp.satisfied_clauses_ratio,
            bcp.residual_binary_delta,
        ];
    }

    out
}
