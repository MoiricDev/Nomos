//! Study X-41 diagnostics: exact Clopper-Pearson 95% UB, 19-root early-stop gate,
//! menu-union recoverability, wrong unanimity, judge calibration, and dialogic elim metrics.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};

use crate::benchmark::BenchmarkCluster;
use crate::cir::ProposalStatus;
use crate::x41::dialogic::DialogicTrace;
use crate::x41::eval::X41ClusterScore;
use crate::x41::quotient::check_pair_session;
use crate::x41::types::X41MenuArmFile;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SelectorRecoveryStats {
    pub arm_id: String,
    pub recoveries_from_k1_failure: usize,
    pub false_rejections_from_k1_success: usize,
    pub net_gain: isize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41MenuDiagnostics {
    pub n_total: usize,
    pub n_groundable: usize,
    pub k1_failures: usize,
    pub menu_union_recoverable_from_k1_failures: usize,
    pub menu_union_eligible_recoverable_from_k1_failures: usize,
    pub menu_union_any_draft_hits_groundable: usize,
    pub clopper_pearson_95_ub_over_n_groundable: f64,
    pub clopper_pearson_95_ub_over_k1_failures: f64,
    pub early_stop_zero_recoverable_triggered: bool,
    pub q_ge_2_count: usize,
    pub q_ge_2_rate: f64,
    pub q_ge_2_groundable_count: usize,
    pub wrong_unanimity_groundable_count: usize,
    pub wrong_unanimity_groundable_rate: f64,
    pub unanimous_3_of_3_wrong_count: usize,
    pub judge_calls: usize,
    pub judge_gold_in_menu_calls: usize,
    pub judge_hits_given_gold_in_menu: usize,
    pub z3_varisat_disagree_count: usize,
    pub z3_unknown_pairs: usize,
    pub selector_recovery: Vec<SelectorRecoveryStats>,
    pub dialogic_queries_asked: usize,
    pub dialogic_query_rate: f64,
    pub dialogic_witness_mean_eliminated: f64,
    pub dialogic_random_mean_eliminated: f64,
    pub dialogic_witness_empty_survivors: usize,
    pub dialogic_random_empty_survivors: usize,
    pub dialogic_witness_wrong_changes_vs_fallback: usize,
    pub dialogic_random_wrong_changes_vs_fallback: usize,
}

/// Exact one-sided Clopper-Pearson 95% upper confidence bound on `Binomial(n, p)` after `k` successes.
pub fn clopper_pearson_upper_95(k: usize, n: usize) -> f64 {
    if n == 0 || k >= n {
        return 1.0;
    }
    if k == 0 {
        return 1.0 - 0.05_f64.powf(1.0 / n as f64);
    }
    let mut ln_fact = vec![0.0_f64; n + 1];
    for i in 1..=n {
        ln_fact[i] = ln_fact[i - 1] + (i as f64).ln();
    }
    let binom_cdf = |p: f64| -> f64 {
        let lp = p.ln();
        let lq = (1.0 - p).ln();
        (0..=k)
            .map(|i| {
                let lc = ln_fact[n] - ln_fact[i] - ln_fact[n - i];
                (lc + (i as f64) * lp + ((n - i) as f64) * lq).exp()
            })
            .sum::<f64>()
    };
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    for _ in 0..90 {
        let mid = 0.5 * (lo + hi);
        if binom_cdf(mid) > 0.05 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

#[allow(clippy::too_many_arguments)]
pub fn compute_menu_diagnostics(
    clusters: &[BenchmarkCluster],
    menu: &X41MenuArmFile,
    k1_scores: &[X41ClusterScore],
    selector_arms: &[(&str, &[X41ClusterScore])],
    fallback_scores: &[X41ClusterScore],
    dial_w_scores: &[X41ClusterScore],
    dial_r_scores: &[X41ClusterScore],
    dial_traces: &[DialogicTrace],
    deadline_ms: u64,
    z3: &mut Z3Session,
) -> X41MenuDiagnostics {
    let menu_map: BTreeMap<&str, _> = menu.cases.iter().map(|c| (c.cluster_id.as_str(), c)).collect();
    let k1_map: BTreeMap<&str, &X41ClusterScore> =
        k1_scores.iter().map(|s| (s.cluster_id.as_str(), s)).collect();
    let judge_map: BTreeMap<&str, &X41ClusterScore> = selector_arms
        .iter()
        .find(|(id, _)| *id == "menu3_witness_judge")
        .map(|(_, sc)| sc.iter().map(|s| (s.cluster_id.as_str(), s)).collect())
        .unwrap_or_default();

    let n_total = clusters.len();
    let mut n_groundable = 0_usize;
    let mut k1_failures = 0_usize;
    let mut recoverable = 0_usize;
    let mut eligible_recoverable = 0_usize;
    let mut any_draft_hits = 0_usize;
    let mut q_ge_2_count = 0_usize;
    let mut q_ge_2_groundable_count = 0_usize;
    let mut wrong_unanimity = 0_usize;
    let mut unanimous_3_of_3_wrong = 0_usize;
    let mut judge_calls = 0_usize;
    let mut judge_gold_in_menu = 0_usize;
    let mut judge_hits_given_gold_in_menu = 0_usize;
    let mut z3_varisat_disagree_count = 0_usize;
    let mut z3_unknown_pairs = 0_usize;

    for cl in clusters {
        let Some(rec) = menu_map.get(cl.cluster_id.as_str()) else {
            continue;
        };
        let q = &rec.quotient;
        if q.q_ground >= 2 {
            q_ge_2_count += 1;
        }
        if q.z3_varisat_disagree {
            z3_varisat_disagree_count += 1;
        }
        z3_unknown_pairs += q.z3_unknown_pairs;
        let called_judge = rec.judge.as_ref().is_some_and(|j| j.called);
        if called_judge {
            judge_calls += 1;
        }
        if !cl.stratum.is_groundable() {
            continue;
        }
        n_groundable += 1;
        if q.q_ground >= 2 {
            q_ge_2_groundable_count += 1;
        }
        let mut gold_in_classes = false;
        for cls in &q.classes {
            if check_pair_session(&cl.gold, &cls.representative, z3).equivalent {
                gold_in_classes = true;
                break;
            }
        }
        let any_draft_gold = gold_in_classes
            || rec.drafts.iter().any(|d| {
                d.admission.admitted
                    && d.admission
                        .parsed_proposal
                        .as_ref()
                        .is_some_and(|p| p.status == ProposalStatus::Ground && check_pair_session(&cl.gold, p, z3).equivalent)
            });
        let eligible_draft_gold = rec.menu_wall_ms <= deadline_ms as f64
            && rec.drafts.iter().any(|d| {
                d.draft.error.is_none()
                    && d.admission.total_latency_ms <= deadline_ms as f64
                    && d.admission.admitted
                    && d.admission
                        .parsed_proposal
                        .as_ref()
                        .is_some_and(|p| p.status == ProposalStatus::Ground && check_pair_session(&cl.gold, p, z3).equivalent)
            });
        if any_draft_gold {
            any_draft_hits += 1;
        }
        let k1_ok = k1_map.get(cl.cluster_id.as_str()).is_some_and(|s| s.verified_success);
        if !k1_ok {
            k1_failures += 1;
            if any_draft_gold {
                recoverable += 1;
            }
            if eligible_draft_gold {
                eligible_recoverable += 1;
            }
        }
        if q.q_ground == 1 && !gold_in_classes && q.abstains.total() == 0 {
            wrong_unanimity += 1;
            if q.classes[0].vote_count == 3 {
                unanimous_3_of_3_wrong += 1;
            }
        }
        if called_judge && gold_in_classes {
            judge_gold_in_menu += 1;
            if judge_map.get(cl.cluster_id.as_str()).is_some_and(|s| s.verified_success) {
                judge_hits_given_gold_in_menu += 1;
            }
        }
    }

    let selector_recovery = selector_arms
        .iter()
        .map(|(arm_id, sc)| {
            let map: BTreeMap<&str, &X41ClusterScore> =
                sc.iter().map(|s| (s.cluster_id.as_str(), s)).collect();
            let mut recov = 0_usize;
            let mut frej = 0_usize;
            for cl in clusters.iter().filter(|c| c.stratum.is_groundable()) {
                let b_ok = k1_map.get(cl.cluster_id.as_str()).is_some_and(|s| s.verified_success);
                let c_ok = map.get(cl.cluster_id.as_str()).is_some_and(|s| s.verified_success);
                if !b_ok && c_ok {
                    recov += 1;
                } else if b_ok && !c_ok {
                    frej += 1;
                }
            }
            SelectorRecoveryStats {
                arm_id: (*arm_id).to_string(),
                recoveries_from_k1_failure: recov,
                false_rejections_from_k1_success: frej,
                net_gain: recov as isize - frej as isize,
            }
        })
        .collect();

    let asked: Vec<&DialogicTrace> = dial_traces.iter().filter(|t| t.asks_query).collect();
    let w_elim_mean = if asked.is_empty() {
        0.0
    } else {
        asked.iter().map(|t| t.witness_eliminated as f64).sum::<f64>() / asked.len() as f64
    };
    let r_elim_mean = if asked.is_empty() {
        0.0
    } else {
        asked.iter().map(|t| t.random_eliminated as f64).sum::<f64>() / asked.len() as f64
    };
    let wc_w = fallback_scores
        .iter()
        .zip(dial_w_scores.iter())
        .filter(|(f, w)| f.verified_success && !w.verified_success)
        .count();
    let wc_r = fallback_scores
        .iter()
        .zip(dial_r_scores.iter())
        .filter(|(f, r)| f.verified_success && !r.verified_success)
        .count();

    X41MenuDiagnostics {
        n_total,
        n_groundable,
        k1_failures,
        menu_union_recoverable_from_k1_failures: recoverable,
        menu_union_eligible_recoverable_from_k1_failures: eligible_recoverable,
        menu_union_any_draft_hits_groundable: any_draft_hits,
        clopper_pearson_95_ub_over_n_groundable: clopper_pearson_upper_95(eligible_recoverable, n_groundable),
        clopper_pearson_95_ub_over_k1_failures: clopper_pearson_upper_95(eligible_recoverable, k1_failures),
        early_stop_zero_recoverable_triggered: eligible_recoverable == 0,
        q_ge_2_count,
        q_ge_2_rate: if n_total > 0 { q_ge_2_count as f64 / n_total as f64 } else { 0.0 },
        q_ge_2_groundable_count,
        wrong_unanimity_groundable_count: wrong_unanimity,
        wrong_unanimity_groundable_rate: if n_groundable > 0 {
            wrong_unanimity as f64 / n_groundable as f64
        } else {
            0.0
        },
        unanimous_3_of_3_wrong_count: unanimous_3_of_3_wrong,
        judge_calls,
        judge_gold_in_menu_calls: judge_gold_in_menu,
        judge_hits_given_gold_in_menu,
        z3_varisat_disagree_count,
        z3_unknown_pairs,
        selector_recovery,
        dialogic_queries_asked: asked.len(),
        dialogic_query_rate: if n_total > 0 { asked.len() as f64 / n_total as f64 } else { 0.0 },
        dialogic_witness_mean_eliminated: w_elim_mean,
        dialogic_random_mean_eliminated: r_elim_mean,
        dialogic_witness_empty_survivors: asked.iter().filter(|t| t.witness_empty_survivors).count(),
        dialogic_random_empty_survivors: asked.iter().filter(|t| t.random_empty_survivors).count(),
        dialogic_witness_wrong_changes_vs_fallback: wc_w,
        dialogic_random_wrong_changes_vs_fallback: wc_r,
    }
}
