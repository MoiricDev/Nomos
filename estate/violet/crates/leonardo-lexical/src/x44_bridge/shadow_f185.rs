//! Shadow `F-185` second-view witness diagnostic and matched-coverage accounting.
//! Strictly shadow: observes disagreements without ever mutating primary admission.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Instant;

use leonardo_core::{DiffClass, FrameVersion, QueryOutcome};
use leonardo_verify::z3_adapter::SmtVal;
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};

use crate::cir::{CirProposal, ProposalStatus, build_diff_smt_spec, eval_domain};

/// Disjoint taxonomy separating compiler disagreement from source ambiguity, solver unknown,
/// and missing observables.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadowDisagreementKind {
    AgreeEquivalent,
    DisagreeCompilerWitness,
    SourceAmbiguity,
    SolverUnknown,
    MissingObservable,
}

/// Frozen pair input for shadow `F-185` replay on identical roots.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShadowF185Input {
    pub root_id: String,
    pub primary: CirProposal,
    pub shadow: CirProposal,
    pub primary_admitted: bool,
    pub primary_correct: Option<bool>,
    pub root_is_groundable: bool,
    pub missing_observable: bool,
    pub resolvable_from_authorized_source: bool,
}

/// Per-root shadow diagnostic record (primary admission is read-only and never altered).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShadowF185Record {
    pub root_id: String,
    pub primary_admitted: bool,
    pub primary_correct: Option<bool>,
    pub root_is_groundable: bool,
    pub primary_status: ProposalStatus,
    pub shadow_status: ProposalStatus,
    pub diff_class: Option<DiffClass>,
    pub disagreement_kind: ShadowDisagreementKind,
    pub replayable_witness: Option<BTreeMap<String, SmtVal>>,
    pub resolvable_from_authorized_source: bool,
    pub shadow_would_abstain: bool,
    pub shadow_latency_ms: f64,
}

/// Aggregated shadow `F-185` replay diagnostics with matched-coverage error reporting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShadowF185Summary {
    pub total_roots: usize,
    pub groundable_roots: usize,
    pub primary_admitted_count: usize,
    pub primary_correct_count: usize,
    pub primary_wrong_admissions: usize,
    pub disagreements_total: usize,
    pub replayable_witness_count: usize,
    pub source_ambiguity_count: usize,
    pub solver_unknown_count: usize,
    pub missing_observable_count: usize,
    pub resolvable_from_authorized_source_count: usize,
    pub wrong_admissions_prevented: usize,
    pub groundable_answers_lost: usize,
    pub shadow_abstentions: usize,
    pub groundable_abstain_misses: usize,
    pub shadow_gate_admitted_count: usize,
    pub shadow_gate_wrong_admissions: usize,
    pub primary_coverage: f64,
    pub shadow_gate_coverage: f64,
    pub primary_selective_error: f64,
    pub shadow_gate_selective_error: f64,
    pub matched_coverage_error_reduction: f64,
    pub total_shadow_latency_ms: f64,
    pub mean_shadow_latency_ms: f64,
}

/// Compare two frozen proposals on identical roots via pooled `Z3Session` in strict shadow mode.
pub fn evaluate_shadow_f185_pair(input: &ShadowF185Input, z3: &mut Z3Session) -> ShadowF185Record {
    let t0 = Instant::now();
    let (diff_class, disagreement_kind, replayable_witness, shadow_would_abstain) =
        if input.missing_observable {
            (None, ShadowDisagreementKind::MissingObservable, None, true)
        } else if input.primary.status == ProposalStatus::AbstainAmbiguous
            || input.shadow.status == ProposalStatus::AbstainAmbiguous
        {
            let both = input.primary.status == ProposalStatus::AbstainAmbiguous
                && input.shadow.status == ProposalStatus::AbstainAmbiguous;
            (None, ShadowDisagreementKind::SourceAmbiguity, None, !both || input.primary_admitted)
        } else if input.primary.status != ProposalStatus::Ground
            || input.shadow.status != ProposalStatus::Ground
        {
            let agree = input.primary.status == input.shadow.status;
            let kind = if agree {
                ShadowDisagreementKind::AgreeEquivalent
            } else {
                ShadowDisagreementKind::DisagreeCompilerWitness
            };
            (None, kind, None, !agree)
        } else {
            compare_ground_pair(&input.primary, &input.shadow, z3)
        };

    ShadowF185Record {
        root_id: input.root_id.clone(),
        primary_admitted: input.primary_admitted,
        primary_correct: input.primary_correct,
        root_is_groundable: input.root_is_groundable,
        primary_status: input.primary.status,
        shadow_status: input.shadow.status,
        diff_class,
        disagreement_kind,
        replayable_witness,
        resolvable_from_authorized_source: input.resolvable_from_authorized_source,
        shadow_would_abstain,
        shadow_latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
    }
}

fn compare_ground_pair(
    primary: &CirProposal,
    shadow: &CirProposal,
    z3: &mut Z3Session,
) -> (Option<DiffClass>, ShadowDisagreementKind, Option<BTreeMap<String, SmtVal>>, bool) {
    let spec = build_diff_smt_spec(primary, shadow);
    let Ok((rep, qp_m, qm_m)) = z3.verify_diff_with_models(
        FrameVersion::v1(1),
        (primary.content_digest(), shadow.content_digest()),
        &spec,
        eval_domain,
        |u| primary.eval_spec(u),
        |u| shadow.eval_spec(u),
    ) else {
        return (None, ShadowDisagreementKind::SolverUnknown, None, true);
    };
    if rep.diff_class == DiffClass::Equivalent {
        return (Some(DiffClass::Equivalent), ShadowDisagreementKind::AgreeEquivalent, None, false);
    }
    let witness = qp_m
        .into_iter()
        .chain(qm_m)
        .find(|u| eval_domain(u) && primary.eval_spec(u) != shadow.eval_spec(u));
    let has_unknown = matches!(
        rep.diff_class,
        DiffClass::Partial { newly_admitted: QueryOutcome::Unknown, .. }
            | DiffClass::Partial { newly_excluded: QueryOutcome::Unknown, .. }
    );
    if has_unknown && witness.is_none() {
        return (Some(rep.diff_class), ShadowDisagreementKind::SolverUnknown, None, true);
    }
    (Some(rep.diff_class), ShadowDisagreementKind::DisagreeCompilerWitness, witness, true)
}

/// Evaluate a batch of frozen pairs in shadow mode and produce matched-coverage summary metrics.
pub fn evaluate_shadow_f185_batch(
    inputs: &[ShadowF185Input],
    z3: &mut Z3Session,
) -> (Vec<ShadowF185Record>, ShadowF185Summary) {
    let records: Vec<ShadowF185Record> = inputs.iter().map(|i| evaluate_shadow_f185_pair(i, z3)).collect();
    let summary = ShadowF185Summary::from_records(&records);
    (records, summary)
}

impl ShadowF185Summary {
    pub fn from_records(records: &[ShadowF185Record]) -> Self {
        let total_roots = records.len();
        let (mut groundable_roots, mut primary_admitted_count) = (0usize, 0usize);
        let (mut primary_correct_count, mut primary_wrong_admissions) = (0usize, 0usize);
        let (mut disagreements_total, mut replayable_witness_count) = (0usize, 0usize);
        let (mut source_ambiguity_count, mut solver_unknown_count, mut missing_observable_count) = (0usize, 0usize, 0usize);
        let (mut resolvable_from_authorized_source_count, mut wrong_admissions_prevented) = (0usize, 0usize);
        let (mut groundable_answers_lost, mut shadow_abstentions, mut groundable_abstain_misses) = (0usize, 0usize, 0usize);
        let (mut shadow_gate_admitted_count, mut shadow_gate_wrong_admissions) = (0usize, 0usize);
        let mut total_shadow_latency_ms = 0.0f64;

        for r in records {
            total_shadow_latency_ms += r.shadow_latency_ms;
            if r.root_is_groundable {
                groundable_roots += 1;
            }
            match r.disagreement_kind {
                ShadowDisagreementKind::AgreeEquivalent => {}
                ShadowDisagreementKind::DisagreeCompilerWitness => disagreements_total += 1,
                ShadowDisagreementKind::SourceAmbiguity => source_ambiguity_count += 1,
                ShadowDisagreementKind::SolverUnknown => solver_unknown_count += 1,
                ShadowDisagreementKind::MissingObservable => missing_observable_count += 1,
            }
            if r.replayable_witness.is_some() {
                replayable_witness_count += 1;
                if r.resolvable_from_authorized_source {
                    resolvable_from_authorized_source_count += 1;
                }
            }
            if r.primary_admitted {
                primary_admitted_count += 1;
                let (is_ok, is_wrong) = (r.primary_correct == Some(true), r.primary_correct == Some(false));
                primary_correct_count += usize::from(is_ok);
                primary_wrong_admissions += usize::from(is_wrong);
                if r.shadow_would_abstain {
                    shadow_abstentions += 1;
                    groundable_abstain_misses += usize::from(r.root_is_groundable);
                    wrong_admissions_prevented += usize::from(is_wrong);
                    groundable_answers_lost += usize::from(is_ok && r.root_is_groundable);
                } else {
                    shadow_gate_admitted_count += 1;
                    shadow_gate_wrong_admissions += usize::from(is_wrong);
                }
            } else if r.root_is_groundable {
                groundable_abstain_misses += 1;
            }
        }

        let primary_selective_error = ratio(primary_wrong_admissions, primary_admitted_count);
        let shadow_gate_selective_error = ratio(shadow_gate_wrong_admissions, shadow_gate_admitted_count);
        Self {
            total_roots,
            groundable_roots,
            primary_admitted_count,
            primary_correct_count,
            primary_wrong_admissions,
            disagreements_total,
            replayable_witness_count,
            source_ambiguity_count,
            solver_unknown_count,
            missing_observable_count,
            resolvable_from_authorized_source_count,
            wrong_admissions_prevented,
            groundable_answers_lost,
            shadow_abstentions,
            groundable_abstain_misses,
            shadow_gate_admitted_count,
            shadow_gate_wrong_admissions,
            primary_coverage: ratio(primary_admitted_count, total_roots),
            shadow_gate_coverage: ratio(shadow_gate_admitted_count, total_roots),
            primary_selective_error,
            shadow_gate_selective_error,
            matched_coverage_error_reduction: primary_selective_error - shadow_gate_selective_error,
            total_shadow_latency_ms,
            mean_shadow_latency_ms: if total_roots == 0 { 0.0 } else { total_shadow_latency_ms / total_roots as f64 },
        }
    }
}

fn ratio(num: usize, den: usize) -> f64 {
    if den == 0 { 0.0 } else { num as f64 / den as f64 }
}
