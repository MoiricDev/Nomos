//! Fixed-sequence `P0 -> P1 -> P2 -> P3 -> P4 -> P5` Study X-47 gate evaluator (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use leonardo_lexical::x46_barb::custodian_audit::CustodianOverlapAttestation;
use serde::{Deserialize, Serialize};

use crate::eval_ladder_score::{X46ScoreSplit, score_x46_ladder, score_x46_ladder_with_outcomes};
use crate::eval_ladder_score_helpers::X46_EDGE_VRAM_CAP_BYTES;
use crate::x47_eval_p4::{eval_p4_x17, load_margins, ols_slope_and_spearman};
use crate::x47_eval_types::{
    P0GateReport, P1GateReport, P2GateReport, P3GateReport, P3StepPoint, P3TransitionViolation,
    P5GateReport, X47CascadeReport, apply_holm_bonferroni, paired_contrast,
};
use crate::x47_gate_sim::GateSimulationReceipt;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X47CascadeConfig {
    pub schema: String,
    pub candidate_arm: String,
    pub overlap_attestation_path: String,
    pub gate_simulation_receipt_path: String,
    pub custodian_runs_dir: String,
    pub p1_real_rung: String,
    pub p1_zero_rung: String,
    pub p1_shuffled_rung: String,
    pub p2_candidate_rung: String,
    pub p2_baseline_rungs_b1_b6: Vec<String>,
    pub p2_baseline_rung_b0: String,
    /// Ordered 32 rung keys for `k = 1..=32` under `custodian_runs_dir`.
    pub p3_step_rungs_k1_to_k32: Vec<String>,
    /// Optional per-root margin map JSON (`{ rung_key: [f64; 1024] }` or `energies/` dir).
    #[serde(default)]
    pub p3_margin_dir: Option<String>,
    pub x17_192_solutions_jsonl: Option<String>,
    pub x17_384_solutions_jsonl: String,
    pub x17_predictions_jsonl: String,
    pub bench48_runs_dir: String,
    pub bench48_candidate_rung: String,
    pub deadline_ms: u64,
}

pub fn evaluate_x47_cascade(cfg: &X47CascadeConfig, out_path: &Path) -> Result<X47CascadeReport> {
    let att: CustodianOverlapAttestation =
        serde_json::from_str(&fs::read_to_string(&cfg.overlap_attestation_path)?)?;
    let sim: GateSimulationReceipt =
        serde_json::from_str(&fs::read_to_string(&cfg.gate_simulation_receipt_path)?)?;

    let tmp_score = out_path
        .parent()
        .unwrap_or_else(|| Path::new("/data/tmp"))
        .join("x47_cascade_tmp");
    let (cust_rep, cust_outcomes) = score_x46_ladder_with_outcomes(
        Path::new(&cfg.custodian_runs_dir),
        X46ScoreSplit::Custodian1024,
        cfg.deadline_ms,
        &tmp_score,
    )?;

    let mut cand_keys: BTreeSet<&str> = BTreeSet::new();
    cand_keys.insert(cfg.p1_real_rung.as_str());
    cand_keys.insert(cfg.p2_candidate_rung.as_str());
    for k in &cfg.p3_step_rungs_k1_to_k32 {
        cand_keys.insert(k.as_str());
    }

    let (mut max_vram, mut max_final, mut max_p95, mut all_vram_ok) = (0u64, 0u64, 0.0_f64, true);
    for &k in &cand_keys {
        if let Some(s) = cust_rep.rung_summaries.get(k) {
            max_vram = max_vram.max(s.peak_vram_bytes.unwrap_or(0));
            max_final = max_final.max(s.final_vram_bytes.unwrap_or(0));
            max_p95 = max_p95.max(s.p95_latency_ms);
            all_vram_ok &= s.vram_within_3072mib.unwrap_or(true)
                && s.final_vram_bytes.unwrap_or(0) == 0
                && s.p95_within_2500ms;
        }
    }
    let p0_ok = att.overlap_audit == 0
        && max_vram <= X46_EDGE_VRAM_CAP_BYTES
        && max_final == 0
        && all_vram_ok;
    let p0 = P0GateReport {
        passed: p0_ok,
        overlap_audit_zero: att.overlap_audit == 0,
        max_peak_vram_bytes: max_vram,
        max_final_vram_bytes: max_final,
        max_p95_latency_ms: max_p95,
        reason: if p0_ok {
            "ok".into()
        } else {
            "overlap or VRAM/latency gate failed".into()
        },
    };

    let get_out = |k: &str| -> Result<&Vec<bool>> {
        cust_outcomes
            .get(k)
            .with_context(|| format!("missing Custodian1024 rung `{k}`"))
    };
    let (r_real, r_zero, r_shuf) = (
        get_out(&cfg.p1_real_rung)?,
        get_out(&cfg.p1_zero_rung)?,
        get_out(&cfg.p1_shuffled_rung)?,
    );
    let mut p1_c = vec![
        paired_contrast("zero", r_real, r_zero),
        paired_contrast("shuffled", r_real, r_shuf),
    ];
    let p1_ok = apply_holm_bonferroni(&mut p1_c, 0.05);
    let p1 = P1GateReport {
        passed: p1_ok,
        real_rate: r_real.iter().filter(|&&b| b).count() as f64 / r_real.len().max(1) as f64,
        zero_rate: r_zero.iter().filter(|&&b| b).count() as f64 / r_zero.len().max(1) as f64,
        shuffled_rate: r_shuf.iter().filter(|&&b| b).count() as f64 / r_shuf.len().max(1) as f64,
        contrasts: p1_c,
    };

    let c_p2 = get_out(&cfg.p2_candidate_rung)?;
    let mut b_rows: Vec<_> = cfg
        .p2_baseline_rungs_b1_b6
        .iter()
        .map(|b| Ok(paired_contrast(b, c_p2, get_out(b)?)))
        .collect::<Result<_>>()?;
    let b6_ok = b_rows.len() == 6 && apply_holm_bonferroni(&mut b_rows, 0.05);
    let mut b0_row = paired_contrast(
        &cfg.p2_baseline_rung_b0,
        c_p2,
        get_out(&cfg.p2_baseline_rung_b0)?,
    );
    b0_row.passed = b0_row.raw_one_sided_p < 0.05 && b0_row.delta_rate > 0.0;
    let p2 = P2GateReport {
        passed: b6_ok && b0_row.passed,
        candidate_rate: c_p2.iter().filter(|&&b| b).count() as f64 / c_p2.len().max(1) as f64,
        baselines_6_holm: b_rows,
        beats_b0: b0_row.passed,
        b0_lexical_contrast: b0_row,
        beats_all_6_holm: b6_ok,
    };

    let mut curve = Vec::with_capacity(cfg.p3_step_rungs_k1_to_k32.len());
    for (idx, rk) in cfg.p3_step_rungs_k1_to_k32.iter().enumerate() {
        let outs = get_out(rk)?;
        let cc = outs.iter().filter(|&&b| b).count();
        curve.push(P3StepPoint {
            k: idx + 1,
            accuracy: cc as f64 / outs.len().max(1) as f64,
            mean_margin: load_margins(cfg.p3_margin_dir.as_deref(), rk, outs),
            correct_count: cc,
            n_total: outs.len(),
        });
    }
    let mut viols = Vec::new();
    for w in curve.windows(2) {
        let ad = w[0].accuracy - w[1].accuracy;
        let md = w[0].mean_margin - w[1].mean_margin;
        if ad > sim.calibrated_p3_delta_acc || md > sim.calibrated_p3_delta_margin {
            viols.push(P3TransitionViolation {
                k_from: w[0].k,
                k_to: w[1].k,
                acc_drop: ad,
                margin_drop: md,
            });
        }
    }
    let accs: Vec<f64> = curve.iter().map(|c| c.accuracy).collect();
    let (slope, rho) = ols_slope_and_spearman(&accs);
    let end_p = if curve.len() == 32 {
        paired_contrast(
            "k1",
            get_out(&cfg.p3_step_rungs_k1_to_k32[31])?,
            get_out(&cfg.p3_step_rungs_k1_to_k32[0])?,
        )
        .raw_one_sided_p
    } else {
        1.0
    };
    let (ak1, ak32) = (
        curve.first().map_or(0.0, |p| p.accuracy),
        curve.last().map_or(0.0, |p| p.accuracy),
    );
    let (mk1, mk32) = (
        curve.first().map_or(0.0, |p| p.mean_margin),
        curve.last().map_or(0.0, |p| p.mean_margin),
    );
    let p3_ok = curve.len() == 32
        && ak32 > ak1
        && end_p < 0.05
        && (mk32 - mk1) >= 0.02
        && slope > 0.0
        && rho > 0.0
        && viols.is_empty();
    let p3 = P3GateReport {
        passed: p3_ok,
        delta_acc_threshold: sim.calibrated_p3_delta_acc,
        delta_margin_threshold: sim.calibrated_p3_delta_margin,
        acc_k1: ak1,
        acc_k32: ak32,
        margin_k1: mk1,
        margin_k32: mk32,
        margin_gain: mk32 - mk1,
        endpoint_mcnemar_p: end_p,
        ols_acc_slope: slope,
        spearman_rho_acc: rho,
        non_inferiority_violations: viols,
        curve,
    };

    let p4 = eval_p4_x17(cfg)?;

    let b48_rep = score_x46_ladder(
        Path::new(&cfg.bench48_runs_dir),
        X46ScoreSplit::SansioBench48,
        cfg.deadline_ms,
        &tmp_score,
    )?;
    let b48_c = b48_rep
        .rung_summaries
        .get(&cfg.bench48_candidate_rung)
        .context("missing bench48 candidate")?;
    let baseline_rates: BTreeMap<String, f64> = b48_rep
        .rung_summaries
        .iter()
        .filter(|(k, _)| k.as_str() != cfg.bench48_candidate_rung)
        .map(|(k, v)| (k.clone(), v.joint_success_rate))
        .collect();
    let beats_b48 = baseline_rates
        .values()
        .all(|&br| b48_c.joint_success_rate >= br);
    let p5 = P5GateReport {
        passed: b48_c.joint_successes > 0 && beats_b48,
        bench48_total: b48_c.total_roots,
        compiled_count: b48_c.compiled_count,
        pure_sansio_count: b48_c.pure_sansio_count,
        tests_passed_count: b48_c.tests_passed_count,
        joint_successes: b48_c.joint_successes,
        joint_success_rate: b48_c.joint_success_rate,
        baseline_rates,
    };

    let mut highest = None;
    let mut all_ok = true;
    for (name, ok) in [
        ("P0", p0.passed),
        ("P1", p1.passed),
        ("P2", p2.passed),
        ("P3", p3.passed),
        ("P4", p4.passed),
        ("P5", p5.passed),
    ] {
        if all_ok && ok {
            highest = Some(name.into());
        } else {
            all_ok = false;
        }
    }
    let _ = fs::remove_dir_all(&tmp_score);
    let out = X47CascadeReport {
        schema: "violet-x47-cascade-report-v1".into(),
        candidate_arm: cfg.candidate_arm.clone(),
        highest_gate_passed: highest,
        all_gates_passed: all_ok,
        p0,
        p1,
        p2,
        p3,
        p4,
        p5,
    };
    if let Some(par) = out_path.parent() {
        fs::create_dir_all(par)?;
    }
    fs::write(out_path, serde_json::to_vec_pretty(&out)?)?;
    Ok(out)
}
