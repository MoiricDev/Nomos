//! Monte Carlo FWER (`<= 5%`) & power calibration (`100,000` trajectories) for:
//! 1) Mid-Phase-2 dual-monitor (`2 x N=128`) abort threshold across `4 checks x 31 transitions = 124` checks.
//! 2) Study X-47 `P3` (`N=1,024`, `31` adjacent `k=1..32` transitions) non-inferiority `(delta_acc, delta_margin)`.
#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};

struct Rng64(u64);

impl Rng64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn uniform_open01(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) * (1.0 / (1_u64 << 53) as f64)
    }

    fn normal01(&mut self) -> f64 {
        let u1 = self.uniform_open01();
        let u2 = self.uniform_open01();
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }

    /// Exact Devroye waiting-time Binomial(n, p) sampler (`p > 0`).
    fn binom(&mut self, n: usize, p: f64) -> usize {
        if p <= 0.0 || n == 0 {
            return 0;
        }
        if p >= 1.0 {
            return n;
        }
        let ln_q = (1.0 - p).ln();
        let mut sum = 0usize;
        let mut k = 0usize;
        loop {
            let geom = (self.uniform_open01().ln() / ln_q).floor() as usize + 1;
            sum = sum.saturating_add(geom);
            if sum > n {
                return k;
            }
            k += 1;
        }
    }

    /// Exact paired `(gains, losses)` drawn from `Multinomial(n; q_gain, q_loss, 1 - q_gain - q_loss)`.
    fn paired_flips(&mut self, n: usize, q_gain: f64, q_loss: f64) -> isize {
        let gains = self.binom(n, q_gain);
        let rem = n - gains;
        let p_cond = (q_loss / (1.0 - q_gain)).clamp(0.0, 1.0);
        let losses = self.binom(rem, p_cond);
        losses as isize - gains as isize
    }
}

fn upper_wilson_95(k: usize, n: usize) -> f64 {
    let n_f = n as f64;
    let p = k as f64 / n_f;
    let z = 1.959_963_984_540_054;
    let z2 = z * z;
    let denom = 1.0 + z2 / n_f;
    let center = p + z2 / (2.0 * n_f);
    let half = z * ((p * (1.0 - p) + z2 / (4.0 * n_f)) / n_f).sqrt();
    ((center + half) / denom).min(1.0)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MonitorSweepRow {
    pub threshold_roots: isize,
    pub threshold_frac: f64,
    pub dual_fwer: f64,
    pub dual_fwer_ci95_upper: f64,
    pub power_drop_10pct_single_check: f64,
    pub power_drop_15pct_single_check: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct P3SweepRow {
    pub delta_acc: f64,
    pub delta_margin: f64,
    pub joint_fwer: f64,
    pub joint_fwer_ci95_upper: f64,
    pub acc_only_fwer: f64,
    pub margin_only_fwer: f64,
    pub power_acc_drop_2pct: f64,
    pub power_margin_drop_02: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GateSimulationReceipt {
    pub schema: String,
    pub trajectories: usize,
    pub rng_seed: u64,
    pub phase2_checks: usize,
    pub phase2_transitions_per_check: usize,
    pub phase2_total_tests: usize,
    pub phase2_monitor_n: usize,
    pub phase2_null_q_discordant: f64,
    pub naive_single_monitor_2root_fwer: f64,
    pub calibrated_dual_monitor_roots: isize,
    pub calibrated_dual_monitor_frac: f64,
    pub calibrated_dual_monitor_fwer: f64,
    pub calibrated_dual_monitor_fwer_ci95_upper: f64,
    pub phase2_sweep: Vec<MonitorSweepRow>,
    pub p3_panel_n: usize,
    pub p3_transitions: usize,
    pub p3_null_q_discordant: f64,
    pub p3_null_margin_step_sd: f64,
    pub calibrated_p3_delta_acc: f64,
    pub calibrated_p3_delta_margin: f64,
    pub calibrated_p3_joint_fwer: f64,
    pub calibrated_p3_joint_fwer_ci95_upper: f64,
    pub p3_sweep: Vec<P3SweepRow>,
}

fn simulate_phase2(rng: &mut Rng64, traj: usize, q_null: f64) -> (f64, Vec<MonitorSweepRow>) {
    let monitor_n = 128usize;
    let checks = 4usize;
    let trans = 31usize;
    let thresholds: Vec<isize> = (2..=8).collect();
    let mut naive_2 = 0usize;
    let mut dual_hits = vec![0usize; thresholds.len()];

    for _ in 0..traj {
        let mut max_single_m1 = isize::MIN;
        let mut max_dual_min = isize::MIN;
        for _ in 0..(checks * trans) {
            let d1 = rng.paired_flips(monitor_n, q_null, q_null);
            let d2 = rng.paired_flips(monitor_n, q_null, q_null);
            max_single_m1 = max_single_m1.max(d1);
            max_dual_min = max_dual_min.max(d1.min(d2));
        }
        if max_single_m1 >= 2 {
            naive_2 += 1;
        }
        for (i, &thr) in thresholds.iter().enumerate() {
            if max_dual_min >= thr {
                dual_hits[i] += 1;
            }
        }
    }

    let power_traj = traj.min(50_000);
    let mut rows = Vec::with_capacity(thresholds.len());
    for (i, &thr) in thresholds.iter().enumerate() {
        let (mut p10, mut p15) = (0usize, 0usize);
        for _ in 0..power_traj {
            let a1 = rng.paired_flips(monitor_n, 0.02, 0.12);
            let a2 = rng.paired_flips(monitor_n, 0.02, 0.12);
            if a1.min(a2) >= thr {
                p10 += 1;
            }
            let b1 = rng.paired_flips(monitor_n, 0.02, 0.17);
            let b2 = rng.paired_flips(monitor_n, 0.02, 0.17);
            if b1.min(b2) >= thr {
                p15 += 1;
            }
        }
        let dual_fwer = dual_hits[i] as f64 / traj as f64;
        rows.push(MonitorSweepRow {
            threshold_roots: thr,
            threshold_frac: thr as f64 / monitor_n as f64,
            dual_fwer,
            dual_fwer_ci95_upper: upper_wilson_95(dual_hits[i], traj),
            power_drop_10pct_single_check: p10 as f64 / power_traj as f64,
            power_drop_15pct_single_check: p15 as f64 / power_traj as f64,
        });
    }
    (naive_2 as f64 / traj as f64, rows)
}

fn simulate_p3(rng: &mut Rng64, traj: usize, q_null: f64, sigma_margin: f64) -> Vec<P3SweepRow> {
    let n_panel = 1024usize;
    let trans = 31usize;
    let pairs: &[(f64, f64)] = &[
        (0.008, 0.006),
        (0.010, 0.008),
        (0.012, 0.008),
        (0.014, 0.009),
        (0.015, 0.010),
        (0.016, 0.010),
        (0.020, 0.012),
    ];
    let mut acc_hits = vec![0usize; pairs.len()];
    let mut mar_hits = vec![0usize; pairs.len()];
    let mut joint_hits = vec![0usize; pairs.len()];

    for _ in 0..traj {
        let mut max_drop_acc = 0.0_f64;
        let mut max_drop_mar = 0.0_f64;
        for _ in 0..trans {
            let drop_acc = rng.paired_flips(n_panel, q_null, q_null) as f64 / n_panel as f64;
            let drop_mar = rng.normal01() * sigma_margin;
            if drop_acc > max_drop_acc {
                max_drop_acc = drop_acc;
            }
            if drop_mar > max_drop_mar {
                max_drop_mar = drop_mar;
            }
        }
        for (i, &(da, dm)) in pairs.iter().enumerate() {
            let a_bad = max_drop_acc > da;
            let m_bad = max_drop_mar > dm;
            if a_bad {
                acc_hits[i] += 1;
            }
            if m_bad {
                mar_hits[i] += 1;
            }
            if a_bad || m_bad {
                joint_hits[i] += 1;
            }
        }
    }

    let power_traj = traj.min(50_000);
    pairs
        .iter()
        .enumerate()
        .map(|(i, &(da, dm))| {
            let (mut pa, mut pm) = (0usize, 0usize);
            for _ in 0..power_traj {
                // True -2.5% accuracy regression (`q_loss=0.033, q_gain=0.008`) or -0.020 margin drop.
                let drop_a = rng.paired_flips(n_panel, 0.008, 0.033) as f64 / n_panel as f64;
                if drop_a > da {
                    pa += 1;
                }
                let drop_m = 0.020 + rng.normal01() * sigma_margin;
                if drop_m > dm {
                    pm += 1;
                }
            }
            P3SweepRow {
                delta_acc: da,
                delta_margin: dm,
                joint_fwer: joint_hits[i] as f64 / traj as f64,
                joint_fwer_ci95_upper: upper_wilson_95(joint_hits[i], traj),
                acc_only_fwer: acc_hits[i] as f64 / traj as f64,
                margin_only_fwer: mar_hits[i] as f64 / traj as f64,
                power_acc_drop_2pct: pa as f64 / power_traj as f64,
                power_margin_drop_02: pm as f64 / power_traj as f64,
            }
        })
        .collect()
}

pub fn run_gate_simulation(
    trajectories: usize,
    out_path: Option<&Path>,
) -> Result<GateSimulationReceipt> {
    let seed = 0x5834_374d_4f4e_3031_u64;
    let mut rng = Rng64(seed);
    let q_p2 = 0.02;
    let q_p3 = 0.008;
    let sigma_m = 0.0025;

    let (naive_2, p2_sweep) = simulate_phase2(&mut rng, trajectories, q_p2);
    let cal_p2 = p2_sweep
        .iter()
        .find(|r| r.dual_fwer_ci95_upper <= 0.05)
        .unwrap_or_else(|| p2_sweep.last().expect("non-empty sweep"));

    let p3_sweep = simulate_p3(&mut rng, trajectories, q_p3, sigma_m);
    let cal_p3 = p3_sweep
        .iter()
        .find(|r| r.joint_fwer_ci95_upper <= 0.05)
        .unwrap_or_else(|| p3_sweep.last().expect("non-empty sweep"));

    let receipt = GateSimulationReceipt {
        schema: "violet-x46b-gate-simulation-v1".into(),
        trajectories,
        rng_seed: seed,
        phase2_checks: 4,
        phase2_transitions_per_check: 31,
        phase2_total_tests: 124,
        phase2_monitor_n: 128,
        phase2_null_q_discordant: q_p2,
        naive_single_monitor_2root_fwer: naive_2,
        calibrated_dual_monitor_roots: cal_p2.threshold_roots,
        calibrated_dual_monitor_frac: cal_p2.threshold_frac,
        calibrated_dual_monitor_fwer: cal_p2.dual_fwer,
        calibrated_dual_monitor_fwer_ci95_upper: cal_p2.dual_fwer_ci95_upper,
        phase2_sweep: p2_sweep,
        p3_panel_n: 1024,
        p3_transitions: 31,
        p3_null_q_discordant: q_p3,
        p3_null_margin_step_sd: sigma_m,
        calibrated_p3_delta_acc: cal_p3.delta_acc,
        calibrated_p3_delta_margin: cal_p3.delta_margin,
        calibrated_p3_joint_fwer: cal_p3.joint_fwer,
        calibrated_p3_joint_fwer_ci95_upper: cal_p3.joint_fwer_ci95_upper,
        p3_sweep,
    };
    if let Some(p) = out_path {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(p, serde_json::to_vec_pretty(&receipt)?)?;
    }
    Ok(receipt)
}
