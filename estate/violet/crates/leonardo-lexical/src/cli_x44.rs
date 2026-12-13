//! CLI commands `export-x44-screen` and `score-x44-screen`.
#![forbid(unsafe_code)]

use std::path::PathBuf;

use anyhow::Result;
use leonardo_lexical::x44_screen::{export_x44_screen, score_x44_screen};

pub fn cmd_export_x44_screen(out_dir: PathBuf) -> Result<()> {
    let manifest = export_x44_screen(&out_dir)?;
    println!("=== X-44-Screen Export PASSED (100% typed_obs sanity) ===");
    println!("sanity_receipt_sha256: {}", manifest.sanity_receipt_sha256);
    for (view, sha) in &manifest.prompts_sha256 {
        let count = manifest.prompts_counts.get(view).copied().unwrap_or(0);
        let path = manifest
            .prompts_paths
            .get(view)
            .map(String::as_str)
            .unwrap_or("");
        println!("  view={view:<22} count={count:>2} sha256={sha} -> {path}");
    }
    println!("manifest: {}", out_dir.join("manifest.json").display());
    Ok(())
}

pub fn cmd_score_x44_screen(runs_dir: PathBuf, deadline_ms: u64, out_dir: PathBuf) -> Result<()> {
    let rep = score_x44_screen(&runs_dir, deadline_ms, &out_dir)?;
    println!("=== Study X-44-Screen Evaluation Summary (deadline={deadline_ms} ms) ===");
    for (key, sum) in &rep.k1_summaries {
        println!(
            "K1 {:<42} | ground={:>2}/{:<2} ({:>5.1}%) | overall={:>2}/{:<2} | wrong_adm={:<2} mal={:<2}",
            key,
            sum.primary_groundable_pass,
            sum.n_groundable,
            sum.primary_groundable_rate * 100.0,
            sum.overall_verified_pass,
            sum.n_total,
            sum.wrong_admission_count,
            sum.malformed_count,
        );
    }
    for d in &rep.alpha_direct_vs_bound {
        println!(
            "ALPHA_DELTA {:<20} {:<7} | direct={:>2}/{:<2} bound={:>2}/{:<2} delta={:+5.1}pp",
            d.arm_id,
            d.panel.as_str(),
            d.alpha_direct_pass,
            d.groundable_n,
            d.alpha_bound_pass,
            d.groundable_n,
            d.direct_minus_bound_pp
        );
    }
    for (key, ms) in &rep.menu3_summaries {
        println!(
            "MENU3 {:<30} | union={:>2}/{:<2} vote={:>2}/{:<2} lexcov={:>2}/{:<2} q>=2={} div={}",
            key,
            ms.union_recoverable_groundable,
            ms.groundable_roots,
            ms.vote_pass_groundable,
            ms.groundable_roots,
            ms.lexcov_pass_groundable,
            ms.groundable_roots,
            ms.q_ge_2_count,
            ms.divergent_menu_count
        );
    }
    let sf = &rep.shadow_f185.two_view_canonical_vs_alpha_bound;
    println!(
        "SHADOW_F185(theta0-sft1) | disagree={} witness={} wrong_prev={} ans_lost={} err_red={:+.3} | menu3_div(can/raw)={}/{}",
        sf.disagreements_total,
        sf.replayable_witness_count,
        sf.wrong_admissions_prevented,
        sf.groundable_answers_lost,
        sf.matched_coverage_error_reduction,
        rep.shadow_f185.theta0_menu3_canonical_divergent,
        rep.shadow_f185.theta0_menu3_raw_divergent,
    );
    println!(
        "QUALIFYING_COMMON_RESIDUALS | Panel A={}/{} (strict_union={}, raw={}) | Panel B={}/{} (strict_union={}, raw={})",
        rep.panel_a.qualifying_common_residuals,
        rep.panel_a.groundable_total,
        rep.panel_a.qualifying_union_strict,
        rep.panel_a.qualifying_raw_residuals,
        rep.panel_b.qualifying_common_residuals,
        rep.panel_b.groundable_total,
        rep.panel_b.qualifying_union_strict,
        rep.panel_b.qualifying_raw_residuals,
    );
    println!("OPENING_VERDICT: {}", rep.opening_verdict);
    println!("report: {}", out_dir.join("x44_screen_report.json").display());
    Ok(())
}
