//! CLI commands `export-x45-train`, `export-x45-eval`, and `score-x45-study`.
#![forbid(unsafe_code)]

use std::path::PathBuf;

use anyhow::Result;
use clap::ValueEnum;
use leonardo_lexical::x45_study::{
    X45ScoreSplit, export_x45_eval, export_x45_train, score_x45_study,
};

#[derive(Clone, Copy, ValueEnum)]
pub enum CliX45ScoreSplit {
    Trainfit,
    Trainholdout,
    Calib,
    Confirm256,
    LegacyConfirm,
    SansioTrain,
    SansioHoldout,
}

impl From<CliX45ScoreSplit> for X45ScoreSplit {
    fn from(v: CliX45ScoreSplit) -> Self {
        match v {
            CliX45ScoreSplit::Trainfit => Self::Trainfit,
            CliX45ScoreSplit::Trainholdout => Self::Trainholdout,
            CliX45ScoreSplit::Calib => Self::Calib,
            CliX45ScoreSplit::Confirm256 => Self::Confirm256,
            CliX45ScoreSplit::LegacyConfirm => Self::LegacyConfirm,
            CliX45ScoreSplit::SansioTrain => Self::SansioTrain,
            CliX45ScoreSplit::SansioHoldout => Self::SansioHoldout,
        }
    }
}

pub fn cmd_export_x45_train(out_dir: PathBuf) -> Result<()> {
    let m = export_x45_train(&out_dir)?;
    println!("=== Study X-45 Matched Training Export PASSED ===");
    println!(
        "total_roots: {} | groundable_z3_verified: {} | sansio_train: {} | max_est_tokens: {} | max_chars: {}",
        m.total_roots, m.groundable_z3_verified, m.sansio_train_examples, m.max_est_tokens, m.max_char_len,
    );
    println!("direct_dnf: {} (sha256={})", m.direct_dnf_path, m.direct_dnf_sha256);
    println!("compact_sir: {} (sha256={})", m.compact_sir_path, m.compact_sir_sha256);
    println!("fit128_direct_dnf: {} (sha256={})", m.fit128_direct_dnf_path, m.fit128_direct_dnf_sha256);
    println!("fit128_compact_sir: {} (sha256={})", m.fit128_compact_sir_path, m.fit128_compact_sir_sha256);
    println!(
        "overlap_audit: unique={} dev_id={} conf_id={} tf={} th={} cal={} c256={} sio_ho={}",
        m.overlap_audit.unique_train_prose,
        m.overlap_audit.id_overlap_dev,
        m.overlap_audit.id_overlap_confirm,
        m.overlap_audit.prose_overlap_trainfit128,
        m.overlap_audit.prose_overlap_trainholdout128,
        m.overlap_audit.prose_overlap_calib32,
        m.overlap_audit.prose_overlap_confirm256,
        m.overlap_audit.sansio_holdout_overlap,
    );
    println!("manifest: {}", out_dir.join("train_manifest.json").display());
    Ok(())
}

pub fn cmd_export_x45_eval(out_dir: PathBuf) -> Result<()> {
    let m = export_x45_eval(&out_dir)?;
    println!("=== Study X-45 Eval Export PASSED (100% typed_obs + 24/24 Sans-I/O rustc sanity) ===");
    println!("sanity_receipt_sha256: {}", m.sanity_receipt_sha256);
    println!("retrieval_metrics_sha256: {}", m.retrieval_metrics_sha256);
    for (k, sha) in &m.prompts_sha256 {
        let n = m.prompts_counts.get(k).copied().unwrap_or(0);
        let p = m.prompts_paths.get(k).map(String::as_str).unwrap_or("");
        println!("  key={k:<36} count={n:>3} sha256={sha} -> {p}");
    }
    println!("manifest: {}", out_dir.join("eval_manifest.json").display());
    Ok(())
}

pub fn cmd_score_x45_study(
    runs_dir: PathBuf,
    split: X45ScoreSplit,
    deadline_ms: u64,
    out_dir: PathBuf,
) -> Result<()> {
    let rep = score_x45_study(&runs_dir, split, deadline_ms, &out_dir)?;
    println!("=== Study X-45 Scorer ({}, deadline={deadline_ms} ms) ===", split.as_str());
    for (k, s) in &rep.arm_summaries {
        println!(
            "ARM {:<28} [{}] | ok={:>3}/{:<3} ({:>5.1}%) unc={:>3} | wa={:<2}(u:{:<2}) ctrl={:<2}(u:{:<2}) syn={:<2} ovf={:<2} | comp={}/{} pure={} | p95={:>6.1}ms",
            k, s.representation, s.joint_successes, s.total_roots, s.joint_success_rate * 100.0,
            s.uncensored_ok, s.wrong_admissions, s.uncensored_wa, s.control_failures, s.uncensored_ctrl,
            s.syntax_errors, s.out_of_contract_dnf_overflow, s.compiled_count, s.total_roots, s.pure_sansio_count,
            s.p95_latency_ms,
        );
    }
    for c in &rep.contrasts {
        println!(
            "CONTRAST {:<28} | delta={:+6.2}pp net={:+4} (W={},L={}) | CP_LB={:+6.3} UB={:+6.3} p={:.4} | {}",
            c.contrast_id, c.paired_delta * 100.0, c.net_wins, c.wins, c.losses,
            c.simultaneous_lb, c.simultaneous_ub, c.exact_one_sided_sign_test_p, c.verdict,
        );
    }
    if let Some(pg) = &rep.promotion_gate {
        println!(
            "PROMOTION {} vs {} | deploy_recommended={} gain_lb={} ctrl0={} wa_ok={} p95_ok={} h1_231={}",
            pg.nominated_key, pg.incumbent_key, pg.deploy_recommended,
            pg.meets_gain_ge_5pp_and_lb_gt_0, pg.zero_new_control_failures,
            pg.no_wrong_admission_increase, pg.p95_latency_ok, pg.h1_sufficiency_ge_231,
        );
    }
    if let Some(sf) = &rep.shadow_f185 {
        println!(
            "SHADOW_F185 {} vs {} | disagree={} wit={} wrong_prev={} lost={} err_red={:+.4}",
            sf.primary_arm, sf.shadow_arm, sf.disagreements_total,
            sf.replayable_witness_count, sf.wrong_admissions_prevented,
            sf.groundable_answers_lost, sf.matched_coverage_error_reduction,
        );
    }
    println!("report: {}", out_dir.join(format!("x45_study_{}_report.json", split.as_str())).display());
    Ok(())
}
