//! Branch-frozen 1-query Dialogic Witness vs. equal-budget random legal question `u_rand in D(u)`.
#![forbid(unsafe_code)]

use std::cmp::Reverse;
use std::collections::BTreeMap;

use leonardo_verify::z3_adapter::SmtVal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::admission::AdmissionStatus;
use crate::benchmark::{BenchmarkCluster, PublicPromptCase};
use crate::cir::{VarName, eval_domain};
use crate::x41::backtrans::{lexical_coverage_score, render_witness_english};
use crate::x41::quotient::QuotientClass;
use crate::x41::selector::{FrozenSelection, SelectorKind, select_from_quotient};
use crate::x41::types::X41MenuCaseRecord;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DialogicQueryPlan {
    pub cluster_id: String,
    pub asks_query: bool,
    pub witness_query: Option<BTreeMap<String, SmtVal>>,
    pub random_query: Option<BTreeMap<String, SmtVal>>,
    pub witness_prompt_english: Option<String>,
    pub witness_true_branch: Option<FrozenSelection>,
    pub witness_false_branch: Option<FrozenSelection>,
    pub random_true_branch: Option<FrozenSelection>,
    pub random_false_branch: Option<FrozenSelection>,
    pub fallback_selection: FrozenSelection,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DialogicTrace {
    pub cluster_id: String,
    pub asks_query: bool,
    pub initial_ground_classes: usize,
    pub witness_surviving_classes: usize,
    pub random_surviving_classes: usize,
    pub witness_eliminated: usize,
    pub random_eliminated: usize,
    pub witness_empty_survivors: bool,
    pub random_empty_survivors: bool,
}

fn u64_from_seed(cluster_id: &str, nonce: u64) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"x41_dialogic_rand_v1:");
    h.update(cluster_id.as_bytes());
    h.update(nonce.to_le_bytes());
    h.finalize().into()
}

/// Samples a deterministic legal input `u_rand in D(u)` strictly independent of candidate CIRs and gold.
pub fn sample_random_legal_input(cluster_id: &str) -> BTreeMap<String, SmtVal> {
    for nonce in 0_u64..1024 {
        let digest = u64_from_seed(cluster_id, nonce);
        let mut obs = BTreeMap::new();
        for (i, var) in VarName::ALL.iter().enumerate() {
            let chunk = u32::from_le_bytes([
                digest[(i * 4) % 32],
                digest[(i * 4 + 1) % 32],
                digest[(i * 4 + 2) % 32],
                digest[(i * 4 + 3) % 32],
            ]) as i64;
            let (lo, hi) = var.domain_bounds();
            let v = lo + (chunk % (hi - lo + 1));
            if var.is_bool() {
                obs.insert(var.as_str().to_string(), SmtVal::Bool(v != 0));
            } else {
                obs.insert(var.as_str().to_string(), SmtVal::Int(v));
            }
        }
        if eval_domain(&obs) {
            return obs;
        }
    }
    unreachable!("D(u) is guaranteed inhabited over finite domain bounds")
}

fn resolve_branch_for_answer(
    case: &PublicPromptCase,
    rec: &X41MenuCaseRecord,
    query: &BTreeMap<String, SmtVal>,
    oracle_answer: bool,
    fallback: &FrozenSelection,
    label: &str,
) -> FrozenSelection {
    if fallback.timed_out {
        return FrozenSelection {
            selector_label: label.to_string(),
            ..fallback.clone()
        };
    }
    let survivors: Vec<&QuotientClass> = rec
        .quotient
        .classes
        .iter()
        .filter(|c| c.representative.eval_spec(query) == oracle_answer)
        .collect();
    let Some(&best) = survivors.iter().max_by_key(|c| {
        (
            lexical_coverage_score(case, &c.representative),
            c.vote_count,
            Reverse(c.ast_complexity),
            Reverse(c.min_draft_idx),
        )
    }) else {
        return FrozenSelection {
            selector_label: label.to_string(),
            ..fallback.clone()
        };
    };
    FrozenSelection {
        cluster_id: case.cluster_id.clone(),
        selector_label: label.to_string(),
        syntax_valid: true,
        admitted: true,
        status: AdmissionStatus::Admitted,
        proposal: Some(best.representative.clone()),
        selected_class_id: Some(best.class_id),
        timed_out: false,
        total_latency_ms: rec.menu_wall_ms,
        detail: format!(
            "Dialogic 1-query branch (ans={oracle_answer}) kept {} classes -> selected class {}",
            survivors.len(),
            best.class_id
        ),
    }
}

/// Freezes the 1-query Dialogic Witness question and BOTH resolution branches BEFORE inspecting gold.
pub fn freeze_dialogic_plan(
    case: &PublicPromptCase,
    rec: &X41MenuCaseRecord,
    deadline_ms: u64,
) -> DialogicQueryPlan {
    let fallback = select_from_quotient(case, rec, SelectorKind::LexCoverage, deadline_ms);
    let q = &rec.quotient;
    // Only ask a minimal witness question when quotient has >= 2 distinct Ground equivalence classes
    // AND fallback is not already abstaining / timed out.
    let first_witness = q.witnesses.first();
    if q.q_ground < 2 || !fallback.admitted || fallback.timed_out || first_witness.is_none() {
        return DialogicQueryPlan {
            cluster_id: case.cluster_id.clone(),
            asks_query: false,
            witness_query: None,
            random_query: None,
            witness_prompt_english: None,
            witness_true_branch: None,
            witness_false_branch: None,
            random_true_branch: None,
            random_false_branch: None,
            fallback_selection: FrozenSelection {
                selector_label: "dialogic_fallback".to_string(),
                ..fallback
            },
        };
    }

    let w = first_witness.expect("checked Some");
    let u_star = w.assignment.clone();
    let u_rand = sample_random_legal_input(&case.cluster_id);
    let prompt_en = if let (Some(ca), Some(cb)) = (q.classes.get(w.class_a), q.classes.get(w.class_b)) {
        render_witness_english(&u_star, &ca.representative, &cb.representative)
    } else {
        w.english.clone()
    };

    DialogicQueryPlan {
        cluster_id: case.cluster_id.clone(),
        asks_query: true,
        witness_true_branch: Some(resolve_branch_for_answer(
            case,
            rec,
            &u_star,
            true,
            &fallback,
            "dialogic_witness",
        )),
        witness_false_branch: Some(resolve_branch_for_answer(
            case,
            rec,
            &u_star,
            false,
            &fallback,
            "dialogic_witness",
        )),
        random_true_branch: Some(resolve_branch_for_answer(
            case,
            rec,
            &u_rand,
            true,
            &fallback,
            "dialogic_random",
        )),
        random_false_branch: Some(resolve_branch_for_answer(
            case,
            rec,
            &u_rand,
            false,
            &fallback,
            "dialogic_random",
        )),
        witness_query: Some(u_star),
        random_query: Some(u_rand),
        witness_prompt_english: Some(prompt_en),
        fallback_selection: FrozenSelection {
            selector_label: "dialogic_fallback".to_string(),
            ..fallback
        },
    }
}

/// Applies the frozen 1-bit oracle answer ONLY during independent post-freeze scoring.
/// On genuinely underspecified/contradictory controls, preserves original abstention/fallback outcome.
pub fn score_frozen_dialogic(
    cluster: &BenchmarkCluster,
    rec: &X41MenuCaseRecord,
    plan: &DialogicQueryPlan,
) -> (FrozenSelection, FrozenSelection, DialogicTrace) {
    let n_classes = rec.quotient.q_ground;
    if !plan.asks_query || !cluster.stratum.is_groundable() {
        return (
            FrozenSelection {
                selector_label: "dialogic_witness".to_string(),
                ..plan.fallback_selection.clone()
            },
            FrozenSelection {
                selector_label: "dialogic_random".to_string(),
                ..plan.fallback_selection.clone()
            },
            DialogicTrace {
                cluster_id: cluster.cluster_id.clone(),
                asks_query: plan.asks_query,
                initial_ground_classes: n_classes,
                witness_surviving_classes: n_classes,
                random_surviving_classes: n_classes,
                witness_eliminated: 0,
                random_eliminated: 0,
                witness_empty_survivors: false,
                random_empty_survivors: false,
            },
        );
    }

    let u_star = plan.witness_query.as_ref().expect("asks_query implies witness");
    let u_rand = plan.random_query.as_ref().expect("asks_query implies random");
    let ans_w = cluster.gold.eval_spec(u_star);
    let ans_r = cluster.gold.eval_spec(u_rand);

    let sel_w = if ans_w {
        plan.witness_true_branch.clone()
    } else {
        plan.witness_false_branch.clone()
    }
    .unwrap_or_else(|| plan.fallback_selection.clone());
    let sel_r = if ans_r {
        plan.random_true_branch.clone()
    } else {
        plan.random_false_branch.clone()
    }
    .unwrap_or_else(|| plan.fallback_selection.clone());

    let surv_w = rec
        .quotient
        .classes
        .iter()
        .filter(|c| c.representative.eval_spec(u_star) == ans_w)
        .count();
    let surv_r = rec
        .quotient
        .classes
        .iter()
        .filter(|c| c.representative.eval_spec(u_rand) == ans_r)
        .count();

    (
        sel_w,
        sel_r,
        DialogicTrace {
            cluster_id: cluster.cluster_id.clone(),
            asks_query: true,
            initial_ground_classes: n_classes,
            witness_surviving_classes: surv_w,
            random_surviving_classes: surv_r,
            witness_eliminated: n_classes.saturating_sub(surv_w),
            random_eliminated: n_classes.saturating_sub(surv_r),
            witness_empty_survivors: surv_w == 0,
            random_empty_survivors: surv_r == 0,
        },
    )
}
