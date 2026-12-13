//! Types and exact McNemar + Holm-Bonferroni helpers for Study X-47 `P0 -> P1 -> P2 -> P3 -> P4 -> P5`
//! fixed-sequence gate scoring (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairedHolmRow {
    pub baseline_id: String,
    pub n_total: usize,
    pub candidate_correct: usize,
    pub baseline_correct: usize,
    pub both_correct: usize,
    pub only_candidate: usize,
    pub only_baseline: usize,
    pub neither: usize,
    pub delta_rate: f64,
    pub raw_one_sided_p: f64,
    pub holm_adjusted_p: f64,
    pub passed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P0GateReport {
    pub passed: bool,
    pub overlap_audit_zero: bool,
    pub max_peak_vram_bytes: u64,
    pub max_final_vram_bytes: u64,
    pub max_p95_latency_ms: f64,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P1GateReport {
    pub passed: bool,
    pub real_rate: f64,
    pub zero_rate: f64,
    pub shuffled_rate: f64,
    pub contrasts: Vec<PairedHolmRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P2GateReport {
    pub passed: bool,
    pub candidate_rate: f64,
    pub baselines_6_holm: Vec<PairedHolmRow>,
    pub b0_lexical_contrast: PairedHolmRow,
    pub beats_all_6_holm: bool,
    pub beats_b0: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P3StepPoint {
    pub k: usize,
    pub accuracy: f64,
    pub mean_margin: f64,
    pub correct_count: usize,
    pub n_total: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P3TransitionViolation {
    pub k_from: usize,
    pub k_to: usize,
    pub acc_drop: f64,
    pub margin_drop: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P3GateReport {
    pub passed: bool,
    pub delta_acc_threshold: f64,
    pub delta_margin_threshold: f64,
    pub acc_k1: f64,
    pub acc_k32: f64,
    pub margin_k1: f64,
    pub margin_k32: f64,
    pub margin_gain: f64,
    pub endpoint_mcnemar_p: f64,
    pub ols_acc_slope: f64,
    pub spearman_rho_acc: f64,
    pub non_inferiority_violations: Vec<P3TransitionViolation>,
    pub curve: Vec<P3StepPoint>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X17SplitBreakdown {
    pub label: String,
    pub n_total: usize,
    pub candidate_correct: usize,
    pub jaccard_correct: usize,
    pub dice_correct: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P4GateReport {
    pub passed: bool,
    pub total_roots: usize,
    pub candidate_correct: usize,
    pub jaccard_correct: usize,
    pub dice_correct: usize,
    pub equal_bag_correct: usize,
    pub equal_bag_total: usize,
    pub contrasts: Vec<PairedHolmRow>,
    pub breakdowns: Vec<X17SplitBreakdown>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P5GateReport {
    pub passed: bool,
    pub bench48_total: usize,
    pub compiled_count: usize,
    pub pure_sansio_count: usize,
    pub tests_passed_count: usize,
    pub joint_successes: usize,
    pub joint_success_rate: f64,
    pub baseline_rates: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X47CascadeReport {
    pub schema: String,
    pub candidate_arm: String,
    pub highest_gate_passed: Option<String>,
    pub all_gates_passed: bool,
    pub p0: P0GateReport,
    pub p1: P1GateReport,
    pub p2: P2GateReport,
    pub p3: P3GateReport,
    pub p4: P4GateReport,
    pub p5: P5GateReport,
}

/// Exact one-sided binomial p-value `P(Bin(n, 0.5) >= k)`.
pub fn exact_binom_ge(k: usize, n: usize) -> f64 {
    if k == 0 {
        return 1.0;
    }
    if k > n {
        return 0.0;
    }
    let mut log_fact = vec![0.0_f64; n + 1];
    for i in 1..=n {
        log_fact[i] = log_fact[i - 1] + (i as f64).ln();
    }
    let log_half_n = -(n as f64) * std::f64::consts::LN_2;
    let mut sum = 0.0_f64;
    for j in k..=n {
        let lp = log_fact[n] - log_fact[j] - log_fact[n - j] + log_half_n;
        sum += lp.exp();
    }
    sum.min(1.0)
}

pub fn paired_contrast(baseline_id: &str, cand: &[bool], base: &[bool]) -> PairedHolmRow {
    assert_eq!(cand.len(), base.len());
    let (mut both, mut oc, mut ob, mut ne) = (0usize, 0usize, 0usize, 0usize);
    for (&c, &b) in cand.iter().zip(base.iter()) {
        match (c, b) {
            (true, true) => both += 1,
            (true, false) => oc += 1,
            (false, true) => ob += 1,
            (false, false) => ne += 1,
        }
    }
    let n = cand.len().max(1);
    let c_cnt = both + oc;
    let b_cnt = both + ob;
    let p = if oc + ob == 0 {
        1.0
    } else {
        exact_binom_ge(oc, oc + ob)
    };
    PairedHolmRow {
        baseline_id: baseline_id.into(),
        n_total: cand.len(),
        candidate_correct: c_cnt,
        baseline_correct: b_cnt,
        both_correct: both,
        only_candidate: oc,
        only_baseline: ob,
        neither: ne,
        delta_rate: (c_cnt as f64 - b_cnt as f64) / n as f64,
        raw_one_sided_p: p,
        holm_adjusted_p: p,
        passed: false,
    }
}

pub fn apply_holm_bonferroni(rows: &mut [PairedHolmRow], alpha: f64) -> bool {
    let m = rows.len();
    if m == 0 {
        return true;
    }
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| {
        rows[a]
            .raw_one_sided_p
            .partial_cmp(&rows[b].raw_one_sided_p)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut running_max = 0.0_f64;
    let mut rejected_prefix = true;
    for (rank, &idx) in order.iter().enumerate() {
        let mult = (m - rank) as f64;
        running_max = running_max.max((rows[idx].raw_one_sided_p * mult).min(1.0));
        rows[idx].holm_adjusted_p = running_max;
        let step_pass =
            rejected_prefix && rows[idx].holm_adjusted_p < alpha && rows[idx].delta_rate > 0.0;
        rejected_prefix &= step_pass;
        rows[idx].passed = step_pass;
    }
    rejected_prefix
}
