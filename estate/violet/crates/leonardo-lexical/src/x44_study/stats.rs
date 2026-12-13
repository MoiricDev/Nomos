//! Exact two-sided Clopper-Pearson binomial intervals at coverage `1 - 0.05/12`
//! (`alpha_i = 0.05/12`) for the 6 prospective paired contrasts, simultaneous lower/upper
//! bounds, exact one-sided sign-test `p`-values, and `p95` latency calculation.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::frames::StudyRepresentation;

/// Bonferroni family size: `6` prospective contrasts x `2` win/loss proportions = `12`.
pub const SIMULTANEOUS_PROPORTION_COUNT: f64 = 12.0;
pub const FAMILYWISE_ALPHA: f64 = 0.05;
pub const PER_PROPORTION_ALPHA: f64 = FAMILYWISE_ALPHA / SIMULTANEOUS_PROPORTION_COUNT;

/// Exact paired binary contrast result with simultaneous Clopper-Pearson bounds.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44PairedContrast {
    pub contrast_id: String,
    pub label: String,
    pub challenger: String,
    pub baseline: String,
    pub n_roots: usize,
    pub challenger_pass: usize,
    pub baseline_pass: usize,
    pub challenger_rate: f64,
    pub baseline_rate: f64,
    pub paired_delta: f64,
    pub wins: usize,
    pub losses: usize,
    pub ties: usize,
    pub net_wins: isize,
    pub alpha_per_proportion: f64,
    pub p_win_low: f64,
    pub p_win_high: f64,
    pub p_loss_low: f64,
    pub p_loss_high: f64,
    pub simultaneous_lb: f64,
    pub simultaneous_ub: f64,
    pub exact_one_sided_sign_test_p: f64,
    pub meets_gain_and_lb: bool,
    pub verdict: String,
}

/// Exact log-factorial `ln(n!)` computed directly for `n <= 4096` (overflow-free).
fn log_factorial(n: usize) -> f64 {
    (2..=n).map(|k| (k as f64).ln()).sum()
}

/// Exact log-space binomial PMF `ln P(Bin(n, p) = k)`.
fn log_binom_pmf(n: usize, k: usize, p: f64) -> f64 {
    let log_c = log_factorial(n) - log_factorial(k) - log_factorial(n - k);
    let t1 = if k == 0 { 0.0 } else { (k as f64) * p.ln() };
    let t2 = if k == n { 0.0 } else { ((n - k) as f64) * (1.0 - p).ln() };
    log_c + t1 + t2
}

/// Exact log-sum-exp over a range of binomial probabilities for numerical stability.
fn sum_binom_range(n: usize, lo: usize, hi: usize, p: f64) -> f64 {
    if lo > hi {
        return 0.0;
    }
    if p <= 0.0 {
        return if lo == 0 { 1.0 } else { 0.0 };
    }
    if p >= 1.0 {
        return if hi == n { 1.0 } else { 0.0 };
    }
    let mut terms = Vec::with_capacity(hi - lo + 1);
    let mut max_lt = f64::NEG_INFINITY;
    for k in lo..=hi {
        let lt = log_binom_pmf(n, k, p);
        if lt > max_lt {
            max_lt = lt;
        }
        terms.push(lt);
    }
    if !max_lt.is_finite() {
        return 0.0;
    }
    let s: f64 = terms.into_iter().map(|t| (t - max_lt).exp()).sum();
    (max_lt + s.ln()).exp().clamp(0.0, 1.0)
}

/// Exact binomial upper tail `P(Bin(n, p) >= k)` (strictly increasing in `p` for `1 <= k <= n`).
pub fn binom_upper_tail(n: usize, k: usize, p: f64) -> f64 {
    if k == 0 { return 1.0; }
    if k > n { return 0.0; }
    sum_binom_range(n, k, n, p)
}

/// Exact binomial lower tail `P(Bin(n, p) <= k)` (strictly decreasing in `p` for `0 <= k < n`).
pub fn binom_lower_tail(n: usize, k: usize, p: f64) -> f64 {
    if k >= n { return 1.0; }
    sum_binom_range(n, 0, k, p)
}

/// Exact two-sided Clopper-Pearson binomial confidence interval `[p_low, p_high]`
/// at coverage `1 - alpha_i` (each tail has probability `alpha_i / 2`), solved via
/// 80-step bisection over the exact binomial CDF (`< 1e-24` width).
pub fn clopper_pearson_interval(k: usize, n: usize, alpha_i: f64) -> (f64, f64) {
    if n == 0 {
        return (0.0, 1.0);
    }
    assert!(k <= n, "k={k} exceeds n={n}");
    let half_alpha = (alpha_i * 0.5).clamp(1e-15, 0.5);

    let p_low = if k == 0 {
        0.0
    } else {
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if binom_upper_tail(n, k, mid) < half_alpha {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };

    let p_high = if k == n {
        1.0
    } else {
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if binom_lower_tail(n, k, mid) > half_alpha {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };

    (p_low, p_high)
}

/// Exact one-sided binomial sign-test `p`-value `P(Bin(wins + losses, 0.5) >= wins)`.
pub fn exact_one_sided_sign_test(wins: usize, discordant: usize) -> f64 {
    if discordant == 0 {
        return 1.0;
    }
    binom_upper_tail(discordant, wins, 0.5)
}

/// Evaluate one prospective paired binary contrast using simultaneous Clopper-Pearson
/// bounds at coverage `1 - 0.05/12` (`simultaneous_lb = p_win_low - p_loss_high`).
pub fn evaluate_paired_contrast(
    contrast_id: &str,
    label: &str,
    challenger: &str,
    baseline: &str,
    challenger_ok: &[bool],
    baseline_ok: &[bool],
) -> X44PairedContrast {
    assert_eq!(challenger_ok.len(), baseline_ok.len());
    let n = challenger_ok.len();
    let (mut c_pass, mut b_pass, mut wins, mut losses) = (0usize, 0usize, 0usize, 0usize);
    for (&c, &b) in challenger_ok.iter().zip(baseline_ok.iter()) {
        if c { c_pass += 1; }
        if b { b_pass += 1; }
        match (c, b) {
            (true, false) => wins += 1,
            (false, true) => losses += 1,
            _ => {}
        }
    }
    let ties = n - wins - losses;
    let net_wins = wins as isize - losses as isize;
    let nf = n.max(1) as f64;
    let c_rate = c_pass as f64 / nf;
    let b_rate = b_pass as f64 / nf;
    let paired_delta = c_rate - b_rate;

    let (p_win_low, p_win_high) = clopper_pearson_interval(wins, n, PER_PROPORTION_ALPHA);
    let (p_loss_low, p_loss_high) = clopper_pearson_interval(losses, n, PER_PROPORTION_ALPHA);
    let simultaneous_lb = p_win_low - p_loss_high;
    let simultaneous_ub = p_win_high - p_loss_low;
    let p_val = exact_one_sided_sign_test(wins, wins + losses);

    let meets_gain_and_lb = paired_delta >= 0.05 && simultaneous_lb > 0.0;
    let verdict = if meets_gain_and_lb {
        "PROMOTE_ELIGIBLE"
    } else if simultaneous_ub < 0.05 {
        "FAVOR_INCUMBENT"
    } else {
        "INCONCLUSIVE"
    }
    .to_string();

    X44PairedContrast {
        contrast_id: contrast_id.into(),
        label: label.into(),
        challenger: challenger.into(),
        baseline: baseline.into(),
        n_roots: n,
        challenger_pass: c_pass,
        baseline_pass: b_pass,
        challenger_rate: c_rate,
        baseline_rate: b_rate,
        paired_delta,
        wins,
        losses,
        ties,
        net_wins,
        alpha_per_proportion: PER_PROPORTION_ALPHA,
        p_win_low,
        p_win_high,
        p_loss_low,
        p_loss_high,
        simultaneous_lb,
        simultaneous_ub,
        exact_one_sided_sign_test_p: p_val,
        meets_gain_and_lb,
        verdict,
    }
}

/// Nearest-rank 95th percentile latency (ms).
pub fn p95_latency_ms(latencies: &[f64]) -> f64 {
    if latencies.is_empty() { return 0.0; }
    let mut sorted = latencies.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let rank = ((0.95 * sorted.len() as f64).ceil() as usize).saturating_sub(1);
    sorted[rank.min(sorted.len() - 1)]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X44ScoreSplit { Calib, Confirm256, LegacyConfirm }

impl X44ScoreSplit {
    pub fn as_str(self) -> &'static str {
        match self { Self::Calib => "calib", Self::Confirm256 => "confirm256", Self::LegacyConfirm => "legacy_confirm" }
    }
    pub fn slot_prefix(self) -> &'static str {
        match self { Self::Calib => "x44-study-calib-", Self::Confirm256 => "x44-study-confirm256-", Self::LegacyConfirm => "x44-study-legacy-confirm-" }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct X44NominationDoc {
    pub nominated_arm: String,
    pub nominated_retriever: String,
    pub calib_report_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44ArmEvalSummary {
    pub arm_key: String,
    pub representation: StudyRepresentation,
    pub total_roots: usize,
    pub joint_successes: usize,
    pub joint_success_rate: f64,
    pub wrong_admissions: usize,
    pub control_failures: usize,
    pub syntax_errors: usize,
    pub out_of_contract_dnf_overflow: usize,
    pub out_of_contract_other: usize,
    pub timeouts: usize,
    pub p95_latency_ms: f64,
    pub p95_within_2500ms: bool,
    pub h1_sufficiency_ge_231: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44ShadowF185Summary {
    pub primary_arm: String,
    pub shadow_arm: String,
    pub total_roots: usize,
    pub disagreements_total: usize,
    pub replayable_witness_count: usize,
    pub wrong_admissions_prevented: usize,
    pub groundable_answers_lost: usize,
    pub primary_selective_error: f64,
    pub shadow_gate_selective_error: f64,
    pub matched_coverage_error_reduction: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44PromotionGate {
    pub nominated_key: String,
    pub incumbent_key: String,
    pub meets_gain_ge_5pp_and_lb_gt_0: bool,
    pub zero_new_control_failures: bool,
    pub no_wrong_admission_increase: bool,
    pub p95_latency_ok: bool,
    pub h1_sufficiency_ge_231: bool,
    pub legacy_confirm_loss_le_1pp: Option<bool>,
    pub deploy_recommended: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44StudyReport {
    pub schema: String,
    pub split: X44ScoreSplit,
    pub deadline_ms: u64,
    pub arm_summaries: BTreeMap<String, X44ArmEvalSummary>,
    pub contrasts: Vec<X44PairedContrast>,
    pub promotion_gate: Option<X44PromotionGate>,
    pub shadow_f185: Option<X44ShadowF185Summary>,
}
