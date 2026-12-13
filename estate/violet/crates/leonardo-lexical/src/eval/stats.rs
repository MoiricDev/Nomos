//! Paired cluster statistics: deterministic bootstrap CI and exact one-sided sign test.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairedComparison {
    pub challenger: String,
    pub baseline: String,
    pub metric: String,
    pub n_clusters: usize,
    pub challenger_mean: f64,
    pub baseline_mean: f64,
    pub paired_delta: f64,
    pub bootstrap_ci95_low: f64,
    pub bootstrap_ci95_high: f64,
    pub wins: usize,
    pub losses: usize,
    pub ties: usize,
    pub exact_one_sided_sign_test_p: f64,
}


/// Paired cluster-mean delta, 95% deterministic bootstrap CI (10,000 resamples),
/// and exact one-sided binomial sign-test p-value (`H1: challenger > baseline`).
pub fn paired_compare(
    challenger_name: &str,
    baseline_name: &str,
    metric_name: &str,
    challenger_scores: &[f64],
    baseline_scores: &[f64],
) -> PairedComparison {
    assert_eq!(challenger_scores.len(), baseline_scores.len());
    let n = challenger_scores.len();
    let diffs: Vec<f64> = challenger_scores
        .iter()
        .zip(baseline_scores.iter())
        .map(|(a, b)| a - b)
        .collect();
    let c_mean = challenger_scores.iter().sum::<f64>() / n as f64;
    let b_mean = baseline_scores.iter().sum::<f64>() / n as f64;
    let delta = c_mean - b_mean;

    let mut wins = 0usize;
    let mut losses = 0usize;
    let mut ties = 0usize;
    for &d in &diffs {
        if d > 1e-12 {
            wins += 1;
        } else if d < -1e-12 {
            losses += 1;
        } else {
            ties += 1;
        }
    }

    // Deterministic 10,000-resample percentile bootstrap CI.
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let resamples = 10_000usize;
    let mut boot = Vec::with_capacity(resamples);
    for _ in 0..resamples {
        let mut sum = 0.0;
        for _ in 0..n {
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            let idx = (seed.wrapping_mul(0x2545_F491_4F6C_DD1D) as usize) % n;
            sum += diffs[idx];
        }
        boot.push(sum / n as f64);
    }
    boot.sort_by(|a, b| a.total_cmp(b));
    let ci_lo = boot[(resamples as f64 * 0.025) as usize];
    let ci_hi = boot[((resamples as f64 * 0.975) as usize).min(resamples - 1)];

    let p_val = exact_one_sided_sign_test(wins, wins + losses);

    PairedComparison {
        challenger: challenger_name.to_string(),
        baseline: baseline_name.to_string(),
        metric: metric_name.to_string(),
        n_clusters: n,
        challenger_mean: c_mean,
        baseline_mean: b_mean,
        paired_delta: delta,
        bootstrap_ci95_low: ci_lo,
        bootstrap_ci95_high: ci_hi,
        wins,
        losses,
        ties,
        exact_one_sided_sign_test_p: p_val,
    }
}

/// Exact one-sided binomial upper tail `P(Bin(m, 0.5) >= wins)`.
pub fn exact_one_sided_sign_test(wins: usize, m: usize) -> f64 {
    if m == 0 {
        return 1.0;
    }
    let mut total = 0.0;
    let log2 = (2.0_f64).ln();
    for k in wins..=m {
        let log_comb = log_factorial(m) - log_factorial(k) - log_factorial(m - k);
        total += (log_comb - (m as f64) * log2).exp();
    }
    total.min(1.0)
}

fn log_factorial(n: usize) -> f64 {
    (2..=n).map(|k| (k as f64).ln()).sum()
}
