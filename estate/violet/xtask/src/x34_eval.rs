//! Study X-34 counterbalanced runner and latency-curve evaluator.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::boundaries::repo_root;
use crate::x34_arms::{
    TrialRecord, run_b0_cdcl, run_b0_reduced, run_h_cheap, run_menu_choice,
};
use crate::x34_gen::{NUM_CHOICES, Stratum, X34Cluster, generate_cohort};
use crate::x34_learn::{fit_linear_weights, run_linear_policy};
use crate::x34_report::{CohortSummary, X34Report, hex_sha256, read_git_head, write_markdown_report};

const PRIMARY_DEADLINE_MS: u64 = 2_000;
const CURVE_DEADLINES_MS: [u64; 4] = [250, 500, 2_000, 10_000];

struct ClusterPass {
    cdcl: TrialRecord,
    red: TrialRecord,
    h_cheap: TrialRecord,
    menu: Vec<(TrialRecord, f64)>,
    lin: Option<TrialRecord>,
    sham: Option<TrialRecord>,
}

pub fn run(out_dir: &Path, runs_dir: &Path, smoke: bool) -> Result<(), String> {
    let root = repo_root()?;
    let out_abs = if out_dir.is_absolute() { out_dir.to_path_buf() } else { root.join(out_dir) };
    fs::create_dir_all(&out_abs).map_err(|e| format!("create out_dir: {e}"))?;
    fs::create_dir_all(runs_dir).map_err(|e| format!("create runs_dir: {e}"))?;

    let git_head = read_git_head(&root);
    let sample = |v: Vec<X34Cluster>| -> Vec<X34Cluster> {
        if smoke { v.into_iter().filter(|c| (c.cluster_id % 16) < 4).collect() } else { v }
    };
    let dev = sample(generate_cohort("dev", 0xDE00_2026_1124, false));
    let confirm = sample(generate_cohort("confirm", 0xC0AF_2026_1124, true));

    let (dev_summary, dev_raw) = eval_cohort(&dev, None, None);
    let triggered = dev_summary.headroom_delta >= 0.05;

    let (learned_weights, dev_final, dev_final_raw, confirm_summary, confirm_raw) = if triggered {
        let train = sample(generate_cohort("train", 0x7A1A_2026_1124, false));
        let weights = fit_linear_weights(&train, PRIMARY_DEADLINE_MS);
        let (dev_with_lin, dev_lin_raw) = eval_cohort(&dev, Some(&weights), Some(0x54A3_0001));
        let (conf_sum, conf_raw) = eval_cohort(&confirm, Some(&weights), Some(0x54A3_0002));
        (Some(weights), dev_with_lin, dev_lin_raw, Some(conf_sum), conf_raw)
    } else {
        let (conf_sum, conf_raw) = eval_cohort(&confirm, None, None);
        (None, dev_summary, dev_raw, Some(conf_sum), conf_raw)
    };

    let recommendation = if triggered {
        let conf = confirm_summary.as_ref().unwrap();
        format!(
            "POSITIVE HEADROOM: dev Oracle-menu delta={:+.4} (>=+0.05); confirm Oracle-menu delta={:+.4}, S-linear={:.4} vs S-sham={:.4}",
            dev_final.headroom_delta, conf.headroom_delta,
            conf.s_linear_rate.unwrap_or(0.0), conf.s_sham_rate.unwrap_or(0.0)
        )
    } else {
        format!(
            "CLOSE INTERFACE: dev Oracle-menu delta={:+.4} (<+0.05 threshold over max baseline {:.4})",
            dev_final.headroom_delta, dev_final.best_baseline_rate
        )
    };

    let report = X34Report {
        study: "X-34".into(),
        git_head,
        primary_deadline_ms: PRIMARY_DEADLINE_MS,
        k_choices: NUM_CHOICES,
        triggered_learnability_test: triggered,
        learned_weights,
        dev: dev_final,
        confirm: confirm_summary,
        recommendation: recommendation.clone(),
    };

    let json_bytes = serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?;
    let report_sha = hex_sha256(&json_bytes);
    fs::write(out_abs.join("result.json"), &json_bytes).map_err(|e| e.to_string())?;
    fs::write(runs_dir.join("x34_dev_raw_trials.json"), serde_json::to_vec_pretty(&dev_final_raw).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    fs::write(runs_dir.join("x34_confirm_raw_trials.json"), serde_json::to_vec_pretty(&confirm_raw).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    write_markdown_report(&out_abs.join("result.md"), &report, &report_sha)?;
    println!("X-34 complete: {recommendation} (result.json sha256={report_sha})");
    Ok(())
}

fn run_cluster_pass(
    c: &X34Cluster,
    forward: bool,
    weights: Option<&[f64; 6]>,
    sham_seed: Option<u64>,
    deadline_ms: u64,
) -> ClusterPass {
    if forward {
        let cdcl = run_b0_cdcl(c, deadline_ms);
        let red = run_b0_reduced(c, deadline_ms);
        let h_cheap = run_h_cheap(c, deadline_ms);
        let menu = (0..NUM_CHOICES).map(|k| run_menu_choice(c, k, deadline_ms)).collect();
        let lin = weights.map(|w| run_linear_policy("S-linear", c, w, None, deadline_ms));
        let sham = weights.map(|w| run_linear_policy("S-sham", c, w, sham_seed, deadline_ms));
        ClusterPass { cdcl, red, h_cheap, menu, lin, sham }
    } else {
        let sham = weights.map(|w| run_linear_policy("S-sham", c, w, sham_seed, deadline_ms));
        let lin = weights.map(|w| run_linear_policy("S-linear", c, w, None, deadline_ms));
        let mut menu: Vec<_> = (0..NUM_CHOICES).rev().map(|k| run_menu_choice(c, k, deadline_ms)).collect();
        menu.reverse();
        let h_cheap = run_h_cheap(c, deadline_ms);
        let red = run_b0_reduced(c, deadline_ms);
        let cdcl = run_b0_cdcl(c, deadline_ms);
        ClusterPass { cdcl, red, h_cheap, menu, lin, sham }
    }
}

fn pass_at(rec: &TrialRecord, dl_ms: u64) -> f64 {
    if rec.certified && (rec.elapsed_ms + rec.overhead_ms) <= (dl_ms as f64) { 1.0 } else { 0.0 }
}

fn oracle_at(menu: &[(TrialRecord, f64)], dl_ms: u64) -> f64 {
    if menu.iter().any(|(r, ov)| r.certified && (r.elapsed_ms + *ov) <= (dl_ms as f64)) { 1.0 } else { 0.0 }
}

fn eval_cohort(
    clusters: &[X34Cluster],
    weights: Option<&[f64; 6]>,
    sham_seed: Option<u64>,
) -> (CohortSummary, Vec<Vec<TrialRecord>>) {
    let n = clusters.len() as f64;
    let cold_t0 = std::time::Instant::now();
    for c in clusters.iter().take(4) {
        let _ = run_b0_cdcl(c, PRIMARY_DEADLINE_MS);
    }
    let cold_start_ms = cold_t0.elapsed().as_secs_f64() * 1000.0;

    let t_b1 = std::time::Instant::now();
    let block1: Vec<ClusterPass> = clusters
        .iter()
        .enumerate()
        .map(|(i, c)| run_cluster_pass(c, i.is_multiple_of(2), weights, sham_seed, PRIMARY_DEADLINE_MS))
        .collect();
    let warm_block1_ms = t_b1.elapsed().as_secs_f64() * 1000.0;

    let t_b2 = std::time::Instant::now();
    let block2: Vec<ClusterPass> = clusters
        .iter()
        .enumerate()
        .map(|(i, c)| run_cluster_pass(c, !i.is_multiple_of(2), weights, sham_seed, PRIMARY_DEADLINE_MS))
        .collect();
    let warm_block2_ms = t_b2.elapsed().as_secs_f64() * 1000.0;

    let mut all_records = Vec::with_capacity(clusters.len() * 2);
    let mut curve_rates: BTreeMap<u64, BTreeMap<String, f64>> = CURVE_DEADLINES_MS
        .iter()
        .map(|&dl| (dl, BTreeMap::new()))
        .collect();
    let mut block1_rates: BTreeMap<String, f64> = BTreeMap::new();
    let mut block2_rates: BTreeMap<String, f64> = BTreeMap::new();
    let mut stratum_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut stratum_sums: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    let (mut block_flips, mut total_overhead_ms) = (0usize, 0.0f64);

    for ((c, p1), p2) in clusters.iter().zip(block1.iter()).zip(block2.iter()) {
        for p in [p1, p2] {
            total_overhead_ms += p.menu.iter().map(|(_, ov)| *ov).sum::<f64>() / (NUM_CHOICES as f64);
        }
        let add_rate = |map: &mut BTreeMap<String, f64>, p: &ClusterPass, dl: u64, denom: f64| {
            *map.entry("B0-cdcl".into()).or_default() += pass_at(&p.cdcl, dl) / denom;
            *map.entry("B0-reduced".into()).or_default() += pass_at(&p.red, dl) / denom;
            *map.entry("H-cheap".into()).or_default() += pass_at(&p.h_cheap, dl) / denom;
            *map.entry("Oracle-menu".into()).or_default() += oracle_at(&p.menu, dl) / denom;
            if let Some(rl) = &p.lin { *map.entry("S-linear".into()).or_default() += pass_at(rl, dl) / denom; }
            if let Some(rs) = &p.sham { *map.entry("S-sham".into()).or_default() += pass_at(rs, dl) / denom; }
        };
        add_rate(&mut block1_rates, p1, PRIMARY_DEADLINE_MS, n);
        add_rate(&mut block2_rates, p2, PRIMARY_DEADLINE_MS, n);
        if (pass_at(&p1.cdcl, PRIMARY_DEADLINE_MS) - pass_at(&p2.cdcl, PRIMARY_DEADLINE_MS)).abs() > 0.5
            || (pass_at(&p1.h_cheap, PRIMARY_DEADLINE_MS) - pass_at(&p2.h_cheap, PRIMARY_DEADLINE_MS)).abs() > 0.5
            || (oracle_at(&p1.menu, PRIMARY_DEADLINE_MS) - oracle_at(&p2.menu, PRIMARY_DEADLINE_MS)).abs() > 0.5
        {
            block_flips += 1;
        }

        let s_name = match c.stratum {
            Stratum::ForcedChain => "forced_chain",
            Stratum::CheckedUnsat => "checked_unsat",
            Stratum::PhaseTransitionHard => "phase_transition_hard",
        }
        .to_string();
        *stratum_counts.entry(s_name.clone()).or_default() += 1;
        let smap = stratum_sums.entry(s_name).or_default();
        add_rate(smap, p1, PRIMARY_DEADLINE_MS, 2.0);
        add_rate(smap, p2, PRIMARY_DEADLINE_MS, 2.0);

        for &dl in &[250u64, 500, 2_000] {
            let map = curve_rates.get_mut(&dl).unwrap();
            add_rate(map, p1, dl, 2.0 * n);
            add_rate(map, p2, dl, 2.0 * n);
        }

        let cdcl_10 = if p1.cdcl.certified { p1.cdcl.clone() } else { run_b0_cdcl(c, 10_000) };
        let red_10 = if p1.red.certified { p1.red.clone() } else { run_b0_reduced(c, 10_000) };
        let h_10 = if p1.h_cheap.certified { p1.h_cheap.clone() } else { run_h_cheap(c, 10_000) };
        let menu_10 = oracle_at(&p1.menu, 10_000) > 0.5
            || (0..NUM_CHOICES).any(|k| {
                let (r, ov) = run_menu_choice(c, k, 10_000);
                r.certified && (r.elapsed_ms + ov) <= 10_000.0
            });
        let m10 = curve_rates.get_mut(&10_000).unwrap();
        *m10.entry("B0-cdcl".into()).or_default() += pass_at(&cdcl_10, 10_000) / n;
        *m10.entry("B0-reduced".into()).or_default() += pass_at(&red_10, 10_000) / n;
        *m10.entry("H-cheap".into()).or_default() += pass_at(&h_10, 10_000) / n;
        *m10.entry("Oracle-menu".into()).or_default() += if menu_10 { 1.0 / n } else { 0.0 };
        if let Some(rl) = &p1.lin {
            let rl10 = if rl.certified { rl.clone() } else { run_linear_policy("S-linear", c, weights.unwrap(), None, 10_000) };
            *m10.entry("S-linear".into()).or_default() += pass_at(&rl10, 10_000) / n;
        }
        if let Some(rs) = &p1.sham {
            let rs10 = if rs.certified { rs.clone() } else { run_linear_policy("S-sham", c, weights.unwrap(), sham_seed, 10_000) };
            *m10.entry("S-sham".into()).or_default() += pass_at(&rs10, 10_000) / n;
        }

        for p in [p1, p2] {
            let mut row = vec![p.cdcl.clone(), p.red.clone(), p.h_cheap.clone()];
            row.extend(p.menu.iter().map(|(r, _)| r.clone()));
            if let Some(rl) = &p.lin { row.push(rl.clone()); }
            if let Some(rs) = &p.sham { row.push(rs.clone()); }
            all_records.push(row);
        }
    }

    let pri = &curve_rates[&PRIMARY_DEADLINE_MS];
    let (b0_cdcl_rate, b0_reduced_rate, h_cheap_rate, oracle_menu_rate) =
        (pri["B0-cdcl"], pri["B0-reduced"], pri["H-cheap"], pri["Oracle-menu"]);
    let best_baseline_rate = b0_cdcl_rate.max(b0_reduced_rate).max(h_cheap_rate);
    let headroom_delta = oracle_menu_rate - best_baseline_rate;
    let s_linear_rate = pri.get("S-linear").copied();
    let s_sham_rate = pri.get("S-sham").copied();
    let linear_vs_sham_delta = s_linear_rate.zip(s_sham_rate).map(|(a, b)| a - b);
    let stratum_primary_rates = stratum_sums
        .into_iter()
        .map(|(s, sums)| {
            let cnt = stratum_counts[&s] as f64;
            (s, sums.into_iter().map(|(k, v)| (k, v / cnt)).collect())
        })
        .collect();

    (
        CohortSummary {
            cohort: clusters.first().map(|c| c.cohort).unwrap_or("empty").into(),
            n_clusters: clusters.len(),
            b0_cdcl_rate,
            b0_reduced_rate,
            h_cheap_rate,
            oracle_menu_rate,
            best_baseline_rate,
            headroom_delta,
            s_linear_rate,
            s_sham_rate,
            linear_vs_sham_delta,
            curve_rates,
            stratum_primary_rates,
            block1_primary_rates: block1_rates,
            block2_primary_rates: block2_rates,
            block_flips,
            cold_start_ms,
            warm_block1_ms,
            warm_block2_ms,
            mean_oracle_overhead_ms: total_overhead_ms / (2.0 * n),
        },
        all_records,
    )
}
