//! Study X-38 pre-confirm nomination schema, gate evaluation, and Markdown/JSON reporting.
#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::eval::{ALL_ARMS, CohortSummary};
use crate::sha256::sha256_hex;
use crate::stats::PairedComparison;
use crate::train::TrainLabelSummary;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConfirmNomination {
    pub study: String,
    pub frozen_at_utc: String,
    pub rule: String,
    pub nominated_arm: String,
    pub nominated_weights_path: String,
    pub nominated_weights_sha256: String,
    pub r_linear_weights_sha256: String,
    pub r_gnn_mlp_weights_sha256: String,
    pub train_cohort_sha256: String,
    pub dev_cohort_sha256: String,
    pub dev_250_rate: f64,
    pub dev_500_rate: f64,
    pub dev_p95_overhead_ms: f64,
    pub runner_up_arm: String,
    pub runner_up_250_rate: f64,
    pub runner_up_500_rate: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReceiptDigest {
    pub stage: String,
    pub path: String,
    pub sha256: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub status: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GateVerdict {
    pub decision: String,
    pub soundness_pass: bool,
    pub overhead_pass: bool,
    pub nominated_clears_baseline_250: bool,
    pub nominated_clears_baseline_500: bool,
    pub nominated_beats_sham: bool,
    pub nominated_beats_h_bcp: bool,
    pub h_bcp_clears_baseline_250: bool,
    pub h_bcp_clears_baseline_500: bool,
    pub rationale: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X38Report {
    pub study: String,
    pub git_head: String,
    pub primary_deadlines_ms: [u64; 2],
    pub curve_deadlines_ms: [u64; 4],
    pub train_summary: TrainLabelSummary,
    pub nomination: ConfirmNomination,
    pub dev: CohortSummary,
    pub confirm: CohortSummary,
    pub verdict: GateVerdict,
    pub receipts: Vec<ReceiptDigest>,
}

/// Select single best learned arm on `dev` (`250 ms` primary, `500 ms` tiebreak, lower p95, `R-gnn-mlp`).
pub fn select_dev_nominee(dev: &CohortSummary) -> (&'static str, &'static str) {
    let g250 = dev.curve_rates[&250]["R-gnn-mlp"];
    let l250 = dev.curve_rates[&250]["R-linear"];
    if (g250 - l250).abs() > 1e-9 {
        return if g250 > l250 { ("R-gnn-mlp", "R-linear") } else { ("R-linear", "R-gnn-mlp") };
    }
    let g500 = dev.curve_rates[&500]["R-gnn-mlp"];
    let l500 = dev.curve_rates[&500]["R-linear"];
    if (g500 - l500).abs() > 1e-9 {
        return if g500 > l500 { ("R-gnn-mlp", "R-linear") } else { ("R-linear", "R-gnn-mlp") };
    }
    let gp95 = dev.overhead_by_arm["R-gnn-mlp"].p95_ms;
    let lp95 = dev.overhead_by_arm["R-linear"].p95_ms;
    if (gp95 - lp95).abs() > 1e-6 {
        return if gp95 < lp95 { ("R-gnn-mlp", "R-linear") } else { ("R-linear", "R-gnn-mlp") };
    }
    ("R-gnn-mlp", "R-linear")
}

fn find_cmp<'a>(c: &'a CohortSummary, arm: &str, base: &str, dl: u64) -> Option<&'a PairedComparison> {
    c.paired_comparisons
        .iter()
        .find(|p| p.arm == arm && p.baseline == base && p.deadline_ms == dl)
}

/// Apply the preregistered confirmatory decision rule on untouched `confirm`.
pub fn evaluate_gate(nom: &ConfirmNomination, confirm: &CohortSummary) -> GateVerdict {
    let arm = nom.nominated_arm.as_str();
    let s = &confirm.soundness;
    let soundness_pass = s.refuted == 0 && s.errors == 0 && s.cross_arm_conflicts == 0;
    let arm_p95 = confirm.overhead_by_arm.get(arm).map(|o| o.p95_ms).unwrap_or(999.0);
    let bcp_p95 = confirm.overhead_by_arm.get("H-bcp").map(|o| o.p95_ms).unwrap_or(999.0);
    let overhead_pass = arm_p95 < 25.0 && bcp_p95 < 25.0;

    let cmp_b250 = find_cmp(confirm, arm, &confirm.best_non_bcp_baseline_250, 250);
    let cmp_b500 = find_cmp(confirm, arm, &confirm.best_non_bcp_baseline_500, 500);
    let nom_250 = cmp_b250.is_some_and(|p| p.delta >= 0.05 && p.sign_test_p_one_sided < 0.05);
    let nom_500 = cmp_b500.is_some_and(|p| p.delta >= 0.05 && p.sign_test_p_one_sided < 0.05);

    let cmp_sham_250 = find_cmp(confirm, arm, "R-sham", 250);
    let cmp_sham_500 = find_cmp(confirm, arm, "R-sham", 500);
    let nom_beats_sham = cmp_sham_250.is_some_and(|p| p.delta > 0.0 && p.sign_test_p_one_sided < 0.05)
        || cmp_sham_500.is_some_and(|p| p.delta > 0.0 && p.sign_test_p_one_sided < 0.05);

    let cmp_bcp_250 = find_cmp(confirm, arm, "H-bcp", 250);
    let cmp_bcp_500 = find_cmp(confirm, arm, "H-bcp", 500);
    let nom_beats_bcp = cmp_bcp_250.is_some_and(|p| p.delta >= 0.02 && p.sign_test_p_one_sided < 0.05)
        || cmp_bcp_500.is_some_and(|p| p.delta >= 0.02 && p.sign_test_p_one_sided < 0.05);

    let bcp_250 = find_cmp(confirm, "H-bcp", &confirm.best_non_bcp_baseline_250, 250)
        .is_some_and(|p| p.delta >= 0.05 && p.sign_test_p_one_sided < 0.05);
    let bcp_500 = find_cmp(confirm, "H-bcp", &confirm.best_non_bcp_baseline_500, 500)
        .is_some_and(|p| p.delta >= 0.05 && p.sign_test_p_one_sided < 0.05);

    let (decision, rationale) = if !soundness_pass || !overhead_pass {
        (
            "CLOSE_SUBSECOND_REOPEN".into(),
            format!("Mandatory gate failed: soundness_pass={soundness_pass}, overhead_pass={overhead_pass} (p95={arm_p95:.3} ms)"),
        )
    } else if (nom_250 || nom_500) && nom_beats_sham && nom_beats_bcp {
        (
            format!("PROMOTE_LEARNED_{arm}"),
            format!(
                "{arm} passed soundness (0 regressions), overhead (p95={arm_p95:.3} ms < 25 ms), cleared >=+0.05 over best non-BCP baseline, beat R-sham, and beat deterministic H-bcp."
            ),
        )
    } else if bcp_250 || bcp_500 {
        (
            "PROMOTE_DETERMINISTIC_H_BCP_NEGATIVE_LEARNED".into(),
            format!(
                "Deterministic H-bcp passed soundness (0 regressions) and overhead (p95={bcp_p95:.3} ms) and cleared >=+0.05 over best non-BCP baseline, while nominated learned {arm} did not materially exceed H-bcp."
            ),
        )
    } else if (nom_250 || nom_500) && nom_beats_sham {
        (
            format!("PROMOTE_LEARNED_{arm}_NO_BCP_MARGIN"),
            format!(
                "{arm} cleared >=+0.05 over best non-BCP baseline and beat R-sham, while H-bcp did not independently clear >=+0.05 (learned vs H-bcp delta below +0.02 or non-significant)."
            ),
        )
    } else {
        (
            "CLOSE_SUBSECOND_REOPEN".into(),
            "Neither the nominated learned arm nor deterministic H-bcp cleared >=+0.05 over max(B0-cdcl, B0-reduced, H-cheap) with p < 0.05 on confirm.".into(),
        )
    };

    GateVerdict {
        decision,
        soundness_pass,
        overhead_pass,
        nominated_clears_baseline_250: nom_250,
        nominated_clears_baseline_500: nom_500,
        nominated_beats_sham: nom_beats_sham,
        nominated_beats_h_bcp: nom_beats_bcp,
        h_bcp_clears_baseline_250: bcp_250,
        h_bcp_clears_baseline_500: bcp_500,
        rationale,
    }
}

/// Inspect a worker receipt file and compute its SHA-256 and timestamps.
pub fn inspect_receipt(stage: &str, path: &Path) -> Result<ReceiptDigest, String> {
    let bytes = fs::read(path).map_err(|e| format!("read receipt {}: {e}", path.display()))?;
    let sha256 = sha256_hex(&bytes);
    let val: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("parse receipt {}: {e}", path.display()))?;
    Ok(ReceiptDigest {
        stage: stage.into(),
        path: path.display().to_string(),
        sha256,
        started_at: val.get("started_at").and_then(|v| v.as_str()).map(Into::into),
        finished_at: val.get("finished_at").and_then(|v| v.as_str()).map(Into::into),
        status: val.get("status").and_then(|v| v.as_str()).map(Into::into),
    })
}

/// Render complete Markdown report for `experiments/X-38/result.md`.
pub fn render_markdown(r: &X38Report, result_json_sha: &str) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# Study X-38: Subsecond (250-500 ms) Leonardo-R Solver-Policy Reopen\n");
    let _ = writeln!(md, "- **Git HEAD**: `{}`", r.git_head);
    let _ = writeln!(md, "- **Primary warm deadlines**: `250 ms` and `500 ms` (curve: `100 / 250 / 500 / 2,000 ms`, 2 interleaved blocks, `--physical-cores 4`)");
    let _ = writeln!(md, "- **Pre-confirm nomination**: `{}` (frozen `{}` before `confirm`, weights SHA-256 `{}`)",
        r.nomination.nominated_arm, r.nomination.frozen_at_utc, r.nomination.nominated_weights_sha256);
    let _ = writeln!(md, "- **Gate verdict**: **`{}`** — {}", r.verdict.decision, r.verdict.rationale);
    let _ = writeln!(md, "- **result.json SHA-256**: `{result_json_sha}`\n");

    let _ = writeln!(md, "## Training Split (`train`, N = {})\n", r.train_summary.n_clusters);
    let _ = writeln!(md, "- Cohort SHA-256: `{}`", r.nomination.train_cohort_sha256);
    let _ = writeln!(md, "- Label cutoff: `{} ms`, pairwise ranking pairs: `{}`, soundness regressions: `{}`",
        r.train_summary.label_cutoff_ms, r.train_summary.total_pairs, r.train_summary.soundness_regressions);
    let _ = writeln!(md, "- `R-linear` weights SHA-256: `{}`", r.nomination.r_linear_weights_sha256);
    let _ = writeln!(md, "- `R-gnn-mlp` weights SHA-256: `{}`\n", r.nomination.r_gnn_mlp_weights_sha256);

    for c in [&r.dev, &r.confirm] {
        let _ = writeln!(md, "## Cohort `{}` (N = {})\n", c.cohort, c.n_clusters);
        let _ = writeln!(md, "- Cohort SHA-256: `{}`", c.cohort_sha256);
        let _ = writeln!(md, "- Cold start: `{:.2} ms` | Block 1: `{:.1} ms` | Block 2: `{:.1} ms` | `block_flips@250`: `{}` | `block_flips@500`: `{}`",
            c.cold_start_ms, c.warm_block1_ms, c.warm_block2_ms, c.block_flips_250, c.block_flips_500);
        let _ = writeln!(md, "- Soundness: `total={}`, `certified_sat={}`, `certified_unsat={}`, `unknown={}`, `refuted={}`, `errors={}`, `cross_arm_conflicts={}`\n",
            c.soundness.total_trials, c.soundness.certified_sat, c.soundness.certified_unsat,
            c.soundness.unknown_deadline, c.soundness.refuted, c.soundness.errors, c.soundness.cross_arm_conflicts);

        let _ = writeln!(md, "### Certified Completion Curve & Selector Overhead\n");
        let _ = writeln!(md, "| Arm | 100 ms | 250 ms (Primary) | 500 ms (Primary) | 2,000 ms | Overhead Mean (ms) | Overhead p95 (ms) |");
        let _ = writeln!(md, "| --- | ---: | ---: | ---: | ---: | ---: | ---: |");
        for arm in ALL_ARMS {
            let (ov_m, ov_p) = c
                .overhead_by_arm
                .get(arm)
                .map(|o| (format!("{:.4}", o.mean_ms), format!("{:.4}", o.p95_ms)))
                .unwrap_or_else(|| ("0.0000".into(), "0.0000".into()));
            let _ = writeln!(md, "| {arm} | {:.4} | {:.4} | {:.4} | {:.4} | {ov_m} | {ov_p} |",
                c.curve_rates[&100][arm], c.curve_rates[&250][arm],
                c.curve_rates[&500][arm], c.curve_rates[&2_000][arm]);
        }

        let _ = writeln!(md, "\n### Per-Stratum Breakdown (250 ms / 500 ms)\n");
        let _ = writeln!(md, "| Stratum | Deadline | B0-cdcl | B0-reduced | H-cheap | H-bcp | R-linear | R-gnn-mlp | R-sham | Oracle-menu |");
        let _ = writeln!(md, "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
        for (dl, smap) in [(250u64, &c.stratum_rates_250), (500u64, &c.stratum_rates_500)] {
            for (stratum, row) in smap {
                let _ = writeln!(md, "| `{stratum}` | {dl} ms | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} |",
                    row["B0-cdcl"], row["B0-reduced"], row["H-cheap"], row["H-bcp"],
                    row["R-linear"], row["R-gnn-mlp"], row["R-sham"], row["Oracle-menu"]);
            }
        }

        let _ = writeln!(md, "\n### Paired Comparisons (N = {} Clusters, 10,000 Bootstrap Resamples, Exact One-Sided Sign Test)\n", c.n_clusters);
        let _ = writeln!(md, "| Deadline | Candidate | Baseline | Delta | 95% Bootstrap CI | Pos / Neg / Tie | Sign-Test p (1-sided) |");
        let _ = writeln!(md, "| ---: | --- | --- | ---: | --- | --- | ---: |");
        for p in &c.paired_comparisons {
            let _ = writeln!(md, "| {} ms | {} | {} | {:+.4} | [{:+.4}, {:+.4}] | {} / {} / {} | {:.6} |",
                p.deadline_ms, p.arm, p.baseline, p.delta, p.ci95_low, p.ci95_high,
                p.n_pos, p.n_neg, p.n_ties, p.sign_test_p_one_sided);
        }
        md.push('\n');
    }

    let _ = writeln!(md, "## Worker Receipts & Provenance\n");
    let _ = writeln!(md, "| Stage | Status | Started (UTC) | Finished (UTC) | Path | SHA-256 |");
    let _ = writeln!(md, "| --- | --- | --- | --- | --- | --- |");
    for rec in &r.receipts {
        let _ = writeln!(md, "| `{}` | `{}` | `{}` | `{}` | `{}` | `{}` |",
            rec.stage,
            rec.status.as_deref().unwrap_or("unknown"),
            rec.started_at.as_deref().unwrap_or("-"),
            rec.finished_at.as_deref().unwrap_or("-"),
            rec.path,
            rec.sha256);
    }
    md
}
