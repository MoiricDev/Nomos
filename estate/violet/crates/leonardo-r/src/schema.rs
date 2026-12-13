//! Serializable evaluation summary and raw-trial schemas for Study X-38.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::arms::TrialRecord;
use crate::stats::PairedComparison;

pub const SOLVE_CUTOFF_MS: u64 = 2_000;
pub const CURVE_DEADLINES_MS: [u64; 4] = [100, 250, 500, 2_000];
pub const PRIMARY_DEADLINES_MS: [u64; 2] = [250, 500];
pub const ALL_ARMS: [&str; 8] = [
    "B0-cdcl",
    "B0-reduced",
    "H-cheap",
    "H-bcp",
    "R-linear",
    "R-gnn-mlp",
    "R-sham",
    "Oracle-menu",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SoundnessSummary {
    pub total_trials: usize,
    pub certified_sat: usize,
    pub certified_unsat: usize,
    pub unknown_deadline: usize,
    pub refuted: usize,
    pub errors: usize,
    pub cross_arm_conflicts: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OverheadStats {
    pub mean_ms: f64,
    pub p95_ms: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CohortSummary {
    pub cohort: String,
    pub cohort_sha256: String,
    pub n_clusters: usize,
    pub sham_source_arm: String,
    pub curve_rates: BTreeMap<u64, BTreeMap<String, f64>>,
    pub stratum_rates_250: BTreeMap<String, BTreeMap<String, f64>>,
    pub stratum_rates_500: BTreeMap<String, BTreeMap<String, f64>>,
    pub block1_rates_250: BTreeMap<String, f64>,
    pub block2_rates_250: BTreeMap<String, f64>,
    pub block1_rates_500: BTreeMap<String, f64>,
    pub block2_rates_500: BTreeMap<String, f64>,
    pub block_flips_250: usize,
    pub block_flips_500: usize,
    pub cold_start_ms: f64,
    pub warm_block1_ms: f64,
    pub warm_block2_ms: f64,
    pub overhead_by_arm: BTreeMap<String, OverheadStats>,
    pub soundness: SoundnessSummary,
    pub best_non_bcp_baseline_250: String,
    pub best_non_bcp_baseline_500: String,
    pub paired_comparisons: Vec<PairedComparison>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RawClusterBlock {
    pub cluster_id: usize,
    pub stratum: String,
    pub block: usize,
    pub forward_order: bool,
    pub records: Vec<TrialRecord>,
}
