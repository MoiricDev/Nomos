//! Interleaved 2-block cohort evaluator for Study X-38 (`100 / 250 / 500 / 2,000 ms`).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Instant;

use crate::arms::{
    TrialRecord, run_b0_cdcl, run_b0_reduced, run_h_bcp, run_h_cheap, run_menu_choice_charged,
    run_r_gnn_mlp, run_r_linear,
};
use crate::dataset::{NUM_CHOICES, X38Cluster, cohort_digest_hex};
use crate::models::{GnnMlpRanker, LinearRanker};
pub use crate::schema::{
    ALL_ARMS, CURVE_DEADLINES_MS, CohortSummary, OverheadStats, PRIMARY_DEADLINES_MS,
    RawClusterBlock, SOLVE_CUTOFF_MS, SoundnessSummary,
};
use crate::stats::{mean_and_p95, paired_comparison};

struct ClusterPass {
    cdcl: TrialRecord,
    red: TrialRecord,
    h_cheap: TrialRecord,
    h_bcp: TrialRecord,
    r_linear: TrialRecord,
    r_gnn: TrialRecord,
    r_sham: TrialRecord,
    menu: Vec<TrialRecord>,
}

impl ClusterPass {
    fn arm_pass(&self, arm: &str, dl: u64) -> f64 {
        let pass = |r: &TrialRecord| r.certified && r.elapsed_ms <= (dl as f64);
        let ok = match arm {
            "B0-cdcl" => pass(&self.cdcl),
            "B0-reduced" => pass(&self.red),
            "H-cheap" => pass(&self.h_cheap),
            "H-bcp" => pass(&self.h_bcp),
            "R-linear" => pass(&self.r_linear),
            "R-gnn-mlp" => pass(&self.r_gnn),
            "R-sham" => pass(&self.r_sham),
            "Oracle-menu" => self.menu.iter().any(pass),
            _ => false,
        };
        if ok { 1.0 } else { 0.0 }
    }

    fn all_records(&self) -> Vec<TrialRecord> {
        let mut out = vec![
            self.cdcl.clone(),
            self.red.clone(),
            self.h_cheap.clone(),
            self.h_bcp.clone(),
            self.r_linear.clone(),
            self.r_gnn.clone(),
            self.r_sham.clone(),
        ];
        out.extend(self.menu.iter().cloned());
        out
    }
}

fn run_cluster_pass(
    c: &X38Cluster,
    forward: bool,
    linear: &LinearRanker,
    gnn: &GnnMlpRanker,
    sham_uses_gnn: bool,
    sham_seed: u64,
) -> ClusterPass {
    let run_sham = || {
        if sham_uses_gnn {
            run_r_gnn_mlp("R-sham", c, gnn, Some(sham_seed), SOLVE_CUTOFF_MS)
        } else {
            run_r_linear("R-sham", c, linear, Some(sham_seed), SOLVE_CUTOFF_MS)
        }
    };
    if forward {
        let cdcl = run_b0_cdcl(c, SOLVE_CUTOFF_MS);
        let red = run_b0_reduced(c, SOLVE_CUTOFF_MS);
        let h_cheap = run_h_cheap(c, SOLVE_CUTOFF_MS);
        let h_bcp = run_h_bcp(c, SOLVE_CUTOFF_MS);
        let r_linear = run_r_linear("R-linear", c, linear, None, SOLVE_CUTOFF_MS);
        let r_gnn = run_r_gnn_mlp("R-gnn-mlp", c, gnn, None, SOLVE_CUTOFF_MS);
        let r_sham = run_sham();
        let menu = (0..NUM_CHOICES)
            .map(|k| run_menu_choice_charged(c, k, gnn, SOLVE_CUTOFF_MS))
            .collect();
        ClusterPass { cdcl, red, h_cheap, h_bcp, r_linear, r_gnn, r_sham, menu }
    } else {
        let mut menu: Vec<_> = (0..NUM_CHOICES)
            .rev()
            .map(|k| run_menu_choice_charged(c, k, gnn, SOLVE_CUTOFF_MS))
            .collect();
        menu.reverse();
        let r_sham = run_sham();
        let r_gnn = run_r_gnn_mlp("R-gnn-mlp", c, gnn, None, SOLVE_CUTOFF_MS);
        let r_linear = run_r_linear("R-linear", c, linear, None, SOLVE_CUTOFF_MS);
        let h_bcp = run_h_bcp(c, SOLVE_CUTOFF_MS);
        let h_cheap = run_h_cheap(c, SOLVE_CUTOFF_MS);
        let red = run_b0_reduced(c, SOLVE_CUTOFF_MS);
        let cdcl = run_b0_cdcl(c, SOLVE_CUTOFF_MS);
        ClusterPass { cdcl, red, h_cheap, h_bcp, r_linear, r_gnn, r_sham, menu }
    }
}

/// Evaluate a cohort across 2 counterbalanced interleaved warm blocks after separate cold start.
pub fn evaluate_cohort(
    clusters: &[X38Cluster],
    linear: &LinearRanker,
    gnn: &GnnMlpRanker,
    sham_uses_gnn: bool,
    sham_seed: u64,
) -> (CohortSummary, Vec<RawClusterBlock>) {
    let n = clusters.len();
    let nf = n.max(1) as f64;
    let cohort_sha256 = cohort_digest_hex(clusters);

    let cold_t0 = Instant::now();
    for c in clusters.iter().take(4) {
        let _ = run_b0_cdcl(c, SOLVE_CUTOFF_MS);
    }
    let cold_start_ms = cold_t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let block1: Vec<ClusterPass> = clusters
        .iter()
        .enumerate()
        .map(|(i, c)| run_cluster_pass(c, i.is_multiple_of(2), linear, gnn, sham_uses_gnn, sham_seed))
        .collect();
    let warm_block1_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    let block2: Vec<ClusterPass> = clusters
        .iter()
        .enumerate()
        .map(|(i, c)| run_cluster_pass(c, !i.is_multiple_of(2), linear, gnn, sham_uses_gnn, sham_seed))
        .collect();
    let warm_block2_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let mut raw_blocks = Vec::with_capacity(n * 2);
    let mut curve_rates: BTreeMap<u64, BTreeMap<String, f64>> =
        CURVE_DEADLINES_MS.iter().map(|&dl| (dl, BTreeMap::new())).collect();
    let mut stratum_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut stratum_250: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    let mut stratum_500: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    let mut block1_rates_250: BTreeMap<String, f64> = BTreeMap::new();
    let mut block2_rates_250: BTreeMap<String, f64> = BTreeMap::new();
    let mut block1_rates_500: BTreeMap<String, f64> = BTreeMap::new();
    let mut block2_rates_500: BTreeMap<String, f64> = BTreeMap::new();
    let mut per_cluster_scores: BTreeMap<(u64, String), Vec<f64>> = BTreeMap::new();
    let mut overheads: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let (mut block_flips_250, mut block_flips_500) = (0usize, 0usize);
    let mut soundness = SoundnessSummary {
        total_trials: 0,
        certified_sat: 0,
        certified_unsat: 0,
        unknown_deadline: 0,
        refuted: 0,
        errors: 0,
        cross_arm_conflicts: 0,
    };

    for ((idx, c), (p1, p2)) in clusters.iter().enumerate().zip(block1.iter().zip(block2.iter())) {
        let s_name = c.stratum.as_str().to_string();
        *stratum_counts.entry(s_name.clone()).or_default() += 1;

        let (mut saw_sat, mut saw_unsat) = (false, false);
        for (blk_id, (p, fwd)) in
            [(1usize, (p1, idx.is_multiple_of(2))), (2usize, (p2, !idx.is_multiple_of(2)))]
        {
            let recs = p.all_records();
            for r in &recs {
                soundness.total_trials += 1;
                match r.outcome_tag.as_str() {
                    "certified_sat" => { soundness.certified_sat += 1; saw_sat = true; }
                    "certified_unsat" => { soundness.certified_unsat += 1; saw_unsat = true; }
                    t if t.starts_with("unknown") => soundness.unknown_deadline += 1,
                    t if t.starts_with("refuted") => soundness.refuted += 1,
                    _ => soundness.errors += 1,
                }
            }
            for (arm_name, r) in [
                ("H-cheap", &p.h_cheap), ("H-bcp", &p.h_bcp),
                ("R-linear", &p.r_linear), ("R-gnn-mlp", &p.r_gnn), ("R-sham", &p.r_sham),
            ] {
                overheads.entry(arm_name.into()).or_default().push(r.overhead_ms);
            }
            for mr in &p.menu {
                overheads.entry("Oracle-menu".into()).or_default().push(mr.overhead_ms);
            }
            raw_blocks.push(RawClusterBlock {
                cluster_id: c.cluster_id, stratum: s_name.clone(), block: blk_id,
                forward_order: fwd, records: recs,
            });
        }
        if saw_sat && saw_unsat {
            soundness.cross_arm_conflicts += 1;
        }

        for arm in ALL_ARMS {
            let (a1_250, a2_250) = (p1.arm_pass(arm, 250), p2.arm_pass(arm, 250));
            let (a1_500, a2_500) = (p1.arm_pass(arm, 500), p2.arm_pass(arm, 500));
            *block1_rates_250.entry(arm.into()).or_default() += a1_250 / nf;
            *block2_rates_250.entry(arm.into()).or_default() += a2_250 / nf;
            *block1_rates_500.entry(arm.into()).or_default() += a1_500 / nf;
            *block2_rates_500.entry(arm.into()).or_default() += a2_500 / nf;
            if (a1_250 - a2_250).abs() > 0.5 { block_flips_250 += 1; }
            if (a1_500 - a2_500).abs() > 0.5 { block_flips_500 += 1; }
            *stratum_250.entry(s_name.clone()).or_default().entry(arm.into()).or_default() +=
                0.5 * (a1_250 + a2_250);
            *stratum_500.entry(s_name.clone()).or_default().entry(arm.into()).or_default() +=
                0.5 * (a1_500 + a2_500);
            for &dl in &CURVE_DEADLINES_MS {
                let avg = 0.5 * (p1.arm_pass(arm, dl) + p2.arm_pass(arm, dl));
                *curve_rates.get_mut(&dl).unwrap().entry(arm.into()).or_default() += avg / nf;
                per_cluster_scores.entry((dl, arm.into())).or_default().push(avg);
            }
        }
    }

    let normalize = |raw: BTreeMap<String, BTreeMap<String, f64>>| {
        raw.into_iter()
            .map(|(s, m)| {
                let cnt = stratum_counts[&s] as f64;
                (s, m.into_iter().map(|(k, v)| (k, v / cnt)).collect())
            })
            .collect()
    };
    let pick_best = |dl: u64| -> String {
        let row = &curve_rates[&dl];
        ["B0-cdcl", "B0-reduced", "H-cheap"]
            .into_iter()
            .max_by(|a, b| row[*a].total_cmp(&row[*b]))
            .unwrap()
            .into()
    };
    let (best_250, best_500) = (pick_best(250), pick_best(500));

    let mut paired_comparisons = Vec::new();
    let mut seed_ctr = 0x38B0_0001u64;
    for (dl, best_b) in [(250u64, &best_250), (500u64, &best_500)] {
        for cand in ["R-gnn-mlp", "R-linear", "H-bcp"] {
            let mut bases: Vec<&str> =
                vec![best_b.as_str(), "B0-cdcl", "B0-reduced", "H-cheap", "R-sham"];
            if cand != "H-bcp" {
                bases.push("H-bcp");
            }
            let mut seen = Vec::new();
            for base in bases {
                if seen.contains(&base) { continue; }
                seen.push(base);
                seed_ctr += 1;
                paired_comparisons.push(paired_comparison(
                    cand, base, dl,
                    &per_cluster_scores[&(dl, cand.into())],
                    &per_cluster_scores[&(dl, base.into())],
                    seed_ctr,
                ));
            }
        }
    }

    let overhead_by_arm = overheads
        .into_iter()
        .map(|(arm, vals)| {
            let (mean_ms, p95_ms) = mean_and_p95(&vals);
            (arm, OverheadStats { mean_ms, p95_ms })
        })
        .collect();

    (
        CohortSummary {
            cohort: clusters.first().map(|c| c.cohort).unwrap_or("empty").into(),
            cohort_sha256,
            n_clusters: n,
            sham_source_arm: if sham_uses_gnn { "R-gnn-mlp".into() } else { "R-linear".into() },
            curve_rates,
            stratum_rates_250: normalize(stratum_250),
            stratum_rates_500: normalize(stratum_500),
            block1_rates_250,
            block2_rates_250,
            block1_rates_500,
            block2_rates_500,
            block_flips_250,
            block_flips_500,
            cold_start_ms,
            warm_block1_ms,
            warm_block2_ms,
            overhead_by_arm,
            soundness,
            best_non_bcp_baseline_250: best_250,
            best_non_bcp_baseline_500: best_500,
            paired_comparisons,
        },
        raw_blocks,
    )
}
