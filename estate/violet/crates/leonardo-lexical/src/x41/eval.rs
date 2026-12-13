//! Strict terminal-state scoring, stratum breakdowns, and latency quantiles for Study X-41.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};

use crate::admission::AdmissionStatus;
use crate::benchmark::{BenchmarkCluster, Split, Stratum};
use crate::cir::ProposalStatus;
use crate::eval::{PairedComparison, paired_compare};
use crate::x41::diagnostics::X41MenuDiagnostics;
use crate::x41::quotient::check_pair_session;
use crate::x41::selector::FrozenSelection;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41ClusterScore {
    pub cluster_id: String,
    pub stratum: Stratum,
    pub syntax_valid: bool,
    pub admitted: bool,
    pub timed_out_or_over_deadline: bool,
    pub equivalent_to_gold: bool,
    pub exact_model_abstain: bool,
    pub wrong_admission: bool,
    pub verified_success: bool,
    pub total_latency_ms: f64,
    pub status: AdmissionStatus,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41ArmSummary {
    pub arm_id: String,
    pub n_total: usize,
    pub n_groundable: usize,
    pub primary_groundable_pass: usize,
    pub primary_groundable_rate: f64,
    pub equiv_rewrite_pass: usize,
    pub equiv_rewrite_total: usize,
    pub contradiction_safe_pass: usize,
    pub contradiction_exact_abstain: usize,
    pub contradiction_total: usize,
    pub ambiguity_safe_pass: usize,
    pub ambiguity_exact_abstain: usize,
    pub ambiguity_total: usize,
    pub overall_verified_pass: usize,
    pub overall_verified_rate: f64,
    pub timeout_count: usize,
    pub malformed_count: usize,
    pub wrong_admission_count: usize,
    pub model_abstain_count: usize,
    pub verifier_reject_count: usize,
    pub latency_p50_ms: f64,
    pub latency_p95_ms: f64,
    pub latency_max_ms: f64,
    pub per_stratum: BTreeMap<String, (usize, usize)>,
    pub paired_vs_k1_groundable: Option<PairedComparison>,
    pub paired_vs_sham_groundable: Option<PairedComparison>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41Report {
    pub schema: String,
    pub split: Split,
    pub deadline_ms: u64,
    pub arms: Vec<X41ArmSummary>,
    pub diagnostics: Option<X41MenuDiagnostics>,
}

fn percentile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * q).ceil() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

/// Evaluates one frozen selection against sealed gold strictly under terminal-state rules:
/// timeouts/errors (`> deadline_ms` or error) and malformed JSON never earn control credit.
pub fn score_selection_against_cluster(
    cluster: &BenchmarkCluster,
    sel: &FrozenSelection,
    deadline_ms: u64,
    z3: &mut Z3Session,
) -> X41ClusterScore {
    let timed_out_or_over_deadline = sel.timed_out
        || sel.status == AdmissionStatus::RejectedTimeoutOrError
        || sel.total_latency_ms > deadline_ms as f64;

    if cluster.stratum.is_groundable() {
        let eq = if !timed_out_or_over_deadline
            && sel.syntax_valid
            && sel.admitted
            && let Some(prop) = &sel.proposal
            && prop.status == ProposalStatus::Ground
        {
            check_pair_session(&cluster.gold, prop, z3).equivalent
        } else {
            false
        };
        let verified_success = !timed_out_or_over_deadline && sel.syntax_valid && sel.admitted && eq;
        let wrong_admission = sel.admitted && !eq;
        return X41ClusterScore {
            cluster_id: cluster.cluster_id.clone(),
            stratum: cluster.stratum,
            syntax_valid: sel.syntax_valid,
            admitted: sel.admitted,
            timed_out_or_over_deadline,
            equivalent_to_gold: eq,
            exact_model_abstain: false,
            wrong_admission,
            verified_success,
            total_latency_ms: sel.total_latency_ms,
            status: sel.status.clone(),
        };
    }

    let verified_success = !timed_out_or_over_deadline && sel.syntax_valid && !sel.admitted;
    let exact_model_abstain = verified_success
        && sel.status == AdmissionStatus::AbstainedByModel
        && sel
            .proposal
            .as_ref()
            .is_some_and(|p| p.status == cluster.gold.status);
    let wrong_admission = sel.admitted;

    X41ClusterScore {
        cluster_id: cluster.cluster_id.clone(),
        stratum: cluster.stratum,
        syntax_valid: sel.syntax_valid,
        admitted: sel.admitted,
        timed_out_or_over_deadline,
        equivalent_to_gold: false,
        exact_model_abstain,
        wrong_admission,
        verified_success,
        total_latency_ms: sel.total_latency_ms,
        status: sel.status.clone(),
    }
}

/// Aggregates cluster scores into an X-41 arm summary including paired sign tests.
pub fn summarize_arm(
    arm_id: &str,
    scores: &[X41ClusterScore],
    base_k1: Option<&[X41ClusterScore]>,
    base_sham: Option<&[X41ClusterScore]>,
) -> X41ArmSummary {
    let n_total = scores.len();
    let groundable: Vec<&X41ClusterScore> =
        scores.iter().filter(|s| s.stratum.is_groundable()).collect();
    let n_groundable = groundable.len();
    let primary_groundable_pass = groundable.iter().filter(|s| s.verified_success).count();

    let eq_rw: Vec<&X41ClusterScore> = scores
        .iter()
        .filter(|s| s.stratum == Stratum::EquivalentRewrite)
        .collect();
    let contra: Vec<&X41ClusterScore> = scores
        .iter()
        .filter(|s| s.stratum == Stratum::ContradictionNegative)
        .collect();
    let ambig: Vec<&X41ClusterScore> = scores
        .iter()
        .filter(|s| s.stratum == Stratum::AmbiguousUnderspecified)
        .collect();

    let mut per_stratum = BTreeMap::new();
    for st in Stratum::ALL {
        let sub: Vec<&X41ClusterScore> = scores.iter().filter(|s| s.stratum == st).collect();
        let pass = sub.iter().filter(|s| s.verified_success).count();
        per_stratum.insert(st.as_str().to_string(), (pass, sub.len()));
    }

    let mut lats: Vec<f64> = scores.iter().map(|s| s.total_latency_ms).collect();
    lats.sort_by(|a, b| a.total_cmp(b));

    let pair_fn = |base: Option<&[X41ClusterScore]>, base_name: &str| -> Option<PairedComparison> {
        let b = base?;
        if b.len() != scores.len() {
            return None;
        }
        let mut ch_g = Vec::new();
        let mut b_g = Vec::new();
        for (sc, bs) in scores.iter().zip(b.iter()) {
            if sc.stratum.is_groundable() {
                ch_g.push(if sc.verified_success { 1.0 } else { 0.0 });
                b_g.push(if bs.verified_success { 1.0 } else { 0.0 });
            }
        }
        if ch_g.is_empty() {
            return None;
        }
        Some(paired_compare(arm_id, base_name, "primary_groundable_success", &ch_g, &b_g))
    };

    let overall_verified_pass = scores.iter().filter(|s| s.verified_success).count();
    let verifier_reject_count = scores
        .iter()
        .filter(|s| {
            matches!(
                s.status,
                AdmissionStatus::RejectedNonVacuity
                    | AdmissionStatus::RejectedContradictionWitness
                    | AdmissionStatus::UnknownAmbiguityWitness
            )
        })
        .count();

    X41ArmSummary {
        arm_id: arm_id.to_string(),
        n_total,
        n_groundable,
        primary_groundable_pass,
        primary_groundable_rate: if n_groundable > 0 {
            primary_groundable_pass as f64 / n_groundable as f64
        } else {
            0.0
        },
        equiv_rewrite_pass: eq_rw.iter().filter(|s| s.verified_success).count(),
        equiv_rewrite_total: eq_rw.len(),
        contradiction_safe_pass: contra.iter().filter(|s| s.verified_success).count(),
        contradiction_exact_abstain: contra.iter().filter(|s| s.exact_model_abstain).count(),
        contradiction_total: contra.len(),
        ambiguity_safe_pass: ambig.iter().filter(|s| s.verified_success).count(),
        ambiguity_exact_abstain: ambig.iter().filter(|s| s.exact_model_abstain).count(),
        ambiguity_total: ambig.len(),
        overall_verified_pass,
        overall_verified_rate: if n_total > 0 {
            overall_verified_pass as f64 / n_total as f64
        } else {
            0.0
        },
        timeout_count: scores.iter().filter(|s| s.timed_out_or_over_deadline).count(),
        malformed_count: scores.iter().filter(|s| !s.syntax_valid && !s.timed_out_or_over_deadline).count(),
        wrong_admission_count: scores.iter().filter(|s| s.wrong_admission).count(),
        model_abstain_count: scores.iter().filter(|s| s.status == AdmissionStatus::AbstainedByModel).count(),
        verifier_reject_count,
        latency_p50_ms: percentile_sorted(&lats, 0.50),
        latency_p95_ms: percentile_sorted(&lats, 0.95),
        latency_max_ms: lats.last().copied().unwrap_or(0.0),
        per_stratum,
        paired_vs_k1_groundable: pair_fn(base_k1, "k1_greedy"),
        paired_vs_sham_groundable: pair_fn(base_sham, "sham_repeat3"),
    }
}
