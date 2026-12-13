//! Exact one-sided binomial sign test, paired bootstrap CIs (10,000 resamples), and p95 helpers.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

pub const BOOTSTRAP_RESAMPLES: usize = 10_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairedComparison {
    pub arm: String,
    pub baseline: String,
    pub deadline_ms: u64,
    pub n_clusters: usize,
    pub arm_rate: f64,
    pub baseline_rate: f64,
    pub delta: f64,
    pub ci95_low: f64,
    pub ci95_high: f64,
    pub n_pos: usize,
    pub n_neg: usize,
    pub n_ties: usize,
    pub sign_test_p_one_sided: f64,
}

/// Exact `C(n, k)` using `u128` (exact for all `n <= 127`).
fn binom_u128(n: usize, k: usize) -> u128 {
    if k > n {
        return 0;
    }
    let k = k.min(n - k);
    let mut res = 1u128;
    for i in 1..=k {
        res = (res * u128::try_from(n - k + i).unwrap()) / u128::try_from(i).unwrap();
    }
    res
}

/// Exact one-sided binomial sign-test p-value for `H1: P(arm > baseline) > 0.5`.
pub fn exact_sign_test_one_sided(n_pos: usize, n_neg: usize) -> f64 {
    let m = n_pos + n_neg;
    if m == 0 {
        return 1.0;
    }
    assert!(m <= 126, "exact u128 binomial supports up to m=126 discordant clusters");
    let mut tail = 0u128;
    for k in n_pos..=m {
        tail += binom_u128(m, k);
    }
    let denom = (1u128 << m) as f64;
    ((tail as f64) / denom).clamp(0.0, 1.0)
}

/// Compute paired cluster delta, exact one-sided sign test, and deterministic 95% bootstrap CI.
pub fn paired_comparison(
    arm: &str,
    baseline: &str,
    deadline_ms: u64,
    arm_scores: &[f64],
    base_scores: &[f64],
    boot_seed: u64,
) -> PairedComparison {
    assert_eq!(arm_scores.len(), base_scores.len());
    let n = arm_scores.len();
    let nf = n.max(1) as f64;
    let arm_rate = arm_scores.iter().sum::<f64>() / nf;
    let baseline_rate = base_scores.iter().sum::<f64>() / nf;

    let mut diffs = Vec::with_capacity(n);
    let (mut n_pos, mut n_neg, mut n_ties) = (0usize, 0usize, 0usize);
    for (&a, &b) in arm_scores.iter().zip(base_scores.iter()) {
        let d = a - b;
        diffs.push(d);
        if d > 1e-9 {
            n_pos += 1;
        } else if d < -1e-9 {
            n_neg += 1;
        } else {
            n_ties += 1;
        }
    }
    let delta = arm_rate - baseline_rate;
    let sign_test_p_one_sided = exact_sign_test_one_sided(n_pos, n_neg);
    let (ci95_low, ci95_high) = bootstrap_mean_ci95(&diffs, BOOTSTRAP_RESAMPLES, boot_seed);

    PairedComparison {
        arm: arm.into(),
        baseline: baseline.into(),
        deadline_ms,
        n_clusters: n,
        arm_rate,
        baseline_rate,
        delta,
        ci95_low,
        ci95_high,
        n_pos,
        n_neg,
        n_ties,
        sign_test_p_one_sided,
    }
}

/// Deterministic 95% percentile bootstrap CI over sample mean.
pub fn bootstrap_mean_ci95(values: &[f64], resamples: usize, seed: u64) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let n = values.len();
    let nf = n as f64;
    let mut state = seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut means = Vec::with_capacity(resamples);
    for _ in 0..resamples {
        let mut acc = 0.0f64;
        for _ in 0..n {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let idx = usize::try_from((state ^ (state >> 32)) % (n as u64)).unwrap();
            acc += values[idx];
        }
        means.push(acc / nf);
    }
    means.sort_by(f64::total_cmp);
    let lo_idx = ((resamples as f64) * 0.025).floor() as usize;
    let hi_idx = (((resamples as f64) * 0.975).ceil() as usize)
        .saturating_sub(1)
        .min(resamples - 1);
    (means[lo_idx], means[hi_idx])
}

/// Compute `(mean, p95)` over a slice of non-negative timings.
pub fn mean_and_p95(values: &[f64]) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let mean = values.iter().sum::<f64>() / (values.len() as f64);
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let idx = (((sorted.len() as f64) * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    (mean, sorted[idx])
}

/// Pure-Rust UTC ISO-8601 timestamp (`YYYY-MM-DDTHH:MM:SSZ`) from system clock.
pub fn utc_now_iso8601() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;

    // Howard Hinnant civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}
