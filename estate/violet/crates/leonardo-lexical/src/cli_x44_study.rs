//! CLI commands `export-x44-train`, `export-x44-worlds`, and `score-x44-study`.
#![forbid(unsafe_code)]

use std::path::PathBuf;

use anyhow::Result;
use clap::ValueEnum;
use leonardo_lexical::x44_study::{
    X44ScoreSplit, export_x44_train, export_x44_worlds, score_x44_study,
};

#[derive(Clone, Copy, ValueEnum)]
pub enum CliX44ScoreSplit {
    Calib,
    Confirm256,
    LegacyConfirm,
}

impl From<CliX44ScoreSplit> for X44ScoreSplit {
    fn from(v: CliX44ScoreSplit) -> Self {
        match v {
            CliX44ScoreSplit::Calib => X44ScoreSplit::Calib,
            CliX44ScoreSplit::Confirm256 => X44ScoreSplit::Confirm256,
            CliX44ScoreSplit::LegacyConfirm => X44ScoreSplit::LegacyConfirm,
        }
    }
}

pub fn cmd_export_x44_train(out_dir: PathBuf) -> Result<()> {
    let m = export_x44_train(&out_dir)?;
    println!("=== Study X-44 Matched Training Export PASSED ===");
    println!("total_roots: {} | groundable_z3_verified: {}", m.total_roots, m.groundable_z3_verified);
    println!("direct_dnf: {} (sha256={})", m.direct_dnf_path, m.direct_dnf_sha256);
    println!("surface_ir: {} (sha256={})", m.surface_ir_path, m.surface_ir_sha256);
    println!(
        "overlap_audit: unique={} dev_id={} conf_id={} dev_pr={} conf_pr={} scr_pr={} cal_pr={} c256_pr={}",
        m.overlap_audit.unique_train_prose,
        m.overlap_audit.id_overlap_dev,
        m.overlap_audit.id_overlap_confirm,
        m.overlap_audit.prose_overlap_dev,
        m.overlap_audit.prose_overlap_confirm,
        m.overlap_audit.prose_overlap_x44_screen,
        m.overlap_audit.prose_overlap_calib32,
        m.overlap_audit.prose_overlap_confirm256,
    );
    println!("manifest: {}", out_dir.join("train_manifest.json").display());
    Ok(())
}

pub fn cmd_export_x44_worlds(out_dir: PathBuf) -> Result<()> {
    let m = export_x44_worlds(&out_dir)?;
    println!("=== Study X-44 Worlds Export PASSED (100% typed_obs sanity) ===");
    println!("sanity_receipt_sha256: {}", m.sanity_receipt_sha256);
    println!("retrieval_metrics_sha256: {}", m.retrieval_metrics_sha256);
    for (k, sha) in &m.prompts_sha256 {
        let n = m.prompts_counts.get(k).copied().unwrap_or(0);
        let p = m.prompts_paths.get(k).map(String::as_str).unwrap_or("");
        println!("  key={k:<32} count={n:>3} sha256={sha} -> {p}");
    }
    println!("manifest: {}", out_dir.join("worlds_manifest.json").display());
    Ok(())
}

pub fn cmd_score_x44_study(
    runs_dir: PathBuf,
    split: X44ScoreSplit,
    deadline_ms: u64,
    out_dir: PathBuf,
) -> Result<()> {
    let rep = score_x44_study(&runs_dir, split, deadline_ms, &out_dir)?;
    println!(
        "=== Study X-44 Scorer ({}, deadline={deadline_ms} ms) ===",
        split.as_str()
    );
    for (k, s) in &rep.arm_summaries {
        println!(
            "ARM {:<26} | ok={:>3}/{:<3} ({:>5.1}%) | wa={:<2} ctrl={:<2} syn={:<2} ovf={:<2} | p95={:>6.1}ms",
            k,
            s.joint_successes,
            s.total_roots,
            s.joint_success_rate * 100.0,
            s.wrong_admissions,
            s.control_failures,
            s.syntax_errors,
            s.out_of_contract_dnf_overflow,
            s.p95_latency_ms,
        );
    }
    for c in &rep.contrasts {
        println!(
            "CONTRAST {:<24} | delta={:+6.2}pp net={:+4} (W={},L={}) | CP_LB={:+6.3} UB={:+6.3} p={:.4} | {}",
            c.contrast_id,
            c.paired_delta * 100.0,
            c.net_wins,
            c.wins,
            c.losses,
            c.simultaneous_lb,
            c.simultaneous_ub,
            c.exact_one_sided_sign_test_p,
            c.verdict,
        );
    }
    if let Some(pg) = &rep.promotion_gate {
        println!(
            "PROMOTION {} vs {} | deploy_recommended={} gain_lb={} ctrl0={} wa_ok={} p95_ok={} h1_231={}",
            pg.nominated_key,
            pg.incumbent_key,
            pg.deploy_recommended,
            pg.meets_gain_ge_5pp_and_lb_gt_0,
            pg.zero_new_control_failures,
            pg.no_wrong_admission_increase,
            pg.p95_latency_ok,
            pg.h1_sufficiency_ge_231,
        );
    }
    if let Some(sf) = &rep.shadow_f185 {
        println!(
            "SHADOW_F185 {} vs {} | disagree={} wit={} wrong_prev={} lost={} err_red={:+.4}",
            sf.primary_arm,
            sf.shadow_arm,
            sf.disagreements_total,
            sf.replayable_witness_count,
            sf.wrong_admissions_prevented,
            sf.groundable_answers_lost,
            sf.matched_coverage_error_reduction,
        );
    }
    println!(
        "report: {}",
        out_dir.join(format!("x44_study_{}_report.json", split.as_str())).display()
    );
    Ok(())
}
