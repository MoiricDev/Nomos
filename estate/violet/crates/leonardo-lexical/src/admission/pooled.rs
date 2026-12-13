//! Pooled `Z3Session` admission path reusing domain `D(u)` across hundreds of queries without spawns.

use std::time::Instant;

use leonardo_core::{DiffClass, DirectionOutcome, FrameVersion};
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_pool::Z3Session;

use super::source_audit::{
    check_numeric_grounding, extract_surface_atoms_for_audit, find_scope_ambiguity_pair,
};
use super::{AdmissionMode, AdmissionStatus, FrozenAdmission};
use crate::b0_lexical::FrozenDraft;
use crate::benchmark::PublicPromptCase;
use crate::cir::{
    BoolProjection, CirProposal, ProposalStatus, build_diff_smt_spec, eval_domain,
    parse_cir_proposal,
};

#[allow(clippy::too_many_arguments)]
fn build_adm(
    case: &PublicPromptCase,
    draft: &FrozenDraft,
    mode: AdmissionMode,
    start: Instant,
    syntax_valid: bool,
    admitted: bool,
    status: AdmissionStatus,
    detail: String,
    parsed_proposal: Option<CirProposal>,
    separating_witness: Option<String>,
    varisat_checked: bool,
    z3_checked: bool,
) -> FrozenAdmission {
    let adm_ms = start.elapsed().as_secs_f64() * 1000.0;
    FrozenAdmission {
        cluster_id: case.cluster_id.clone(),
        model_id: draft.model_id.clone(),
        decoding_mode: draft.decoding_mode.clone(),
        admission_mode: mode,
        syntax_valid,
        admitted,
        status,
        detail,
        parsed_proposal,
        draft_latency_ms: draft.latency_ms,
        admission_latency_ms: adm_ms,
        total_latency_ms: draft.latency_ms + adm_ms,
        separating_witness,
        varisat_checked,
        z3_checked,
    }
}

/// Evaluates a frozen draft using a persistent `Z3Session` already loaded with `domain_smt2()`.
pub fn admit_draft_session(
    case: &PublicPromptCase,
    draft: &FrozenDraft,
    mode: AdmissionMode,
    z3: &mut Z3Session,
) -> FrozenAdmission {
    let start = Instant::now();
    let allow_extract = draft.decoding_mode == "free";
    if let Some(err) = &draft.error {
        return build_adm(case, draft, mode, start, false, false, AdmissionStatus::RejectedTimeoutOrError, format!("draft generation error: {err}"), None, None, false, false);
    }
    let proposal = match parse_cir_proposal(&draft.raw_output, allow_extract) {
        Ok(p) => p,
        Err(e) => return build_adm(case, draft, mode, start, false, false, AdmissionStatus::RejectedSyntax, e, None, None, false, false),
    };
    if proposal.status != ProposalStatus::Ground {
        let msg = format!("candidate emitted {:?}", proposal.status);
        return build_adm(case, draft, mode, start, true, false, AdmissionStatus::AbstainedByModel, msg, Some(proposal), None, false, false);
    }
    if mode == AdmissionMode::Direct {
        let ok = z3.check_reachable(&proposal.spec_smt2()).unwrap_or(false);
        let (st, msg) = if ok { (AdmissionStatus::Admitted, "direct satisfiability check passed") } else { (AdmissionStatus::RejectedNonVacuity, "overall spec formula unsatisfiable") };
        return build_adm(case, draft, mode, start, true, ok, st, msg.into(), Some(proposal), None, false, true);
    }

    if !z3.check_reachable(&proposal.precondition_smt2()).unwrap_or(false) {
        return build_adm(case, draft, mode, start, true, false, AdmissionStatus::RejectedNonVacuity, "SpecFrame non-vacuity failed: precondition unsatisfiable".into(), Some(proposal), None, false, true);
    }
    let pos_expr = format!("(and {} {})", proposal.precondition_smt2(), proposal.rule_smt2());
    if !z3.check_reachable(&pos_expr).unwrap_or(false) {
        return build_adm(case, draft, mode, start, true, false, AdmissionStatus::RejectedNonVacuity, "SpecFrame non-vacuity failed: precondition /\\ rule unsatisfiable".into(), Some(proposal), None, false, true);
    }
    let neg_expr = format!("(and {} (not {}))", proposal.precondition_smt2(), proposal.rule_smt2());
    if !z3.check_reachable(&neg_expr).unwrap_or(false) {
        return build_adm(case, draft, mode, start, true, false, AdmissionStatus::RejectedNonVacuity, "SpecFrame non-vacuity failed: rule is vacuously true".into(), Some(proposal), None, false, true);
    }
    let proj = BoolProjection::compile(&proposal, &proposal);
    let varisat_ok = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1), proposal.content_digest(), proposal.content_digest(),
        &proj.d_circuit, &proj.o_circuit, &proj.n_circuit, None,
    ).is_ok_and(|r| r.non_vacuous && r.diff_class == DiffClass::Equivalent);
    if !varisat_ok {
        return build_adm(case, draft, mode, start, true, false, AdmissionStatus::RejectedNonVacuity, "Varisat Boolean-projection non-vacuity check failed".into(), Some(proposal), None, true, true);
    }

    if let Some(msg) = check_numeric_grounding(&case.source_prose, &proposal) {
        return build_adm(case, draft, mode, start, true, false, AdmissionStatus::UnknownAmbiguityWitness, msg.clone(), Some(proposal), Some(msg), true, true);
    }
    if let Some(msg) = check_source_contradiction_session(&case.source_prose, z3) {
        return build_adm(case, draft, mode, start, true, false, AdmissionStatus::RejectedContradictionWitness, msg.clone(), Some(proposal), Some(msg), true, true);
    }
    if let Some(msg) = check_scope_ambiguity_session(&case.source_prose, z3) {
        return build_adm(case, draft, mode, start, true, false, AdmissionStatus::UnknownAmbiguityWitness, "Unknown(AmbiguityWitness): competing syntactic groupings".into(), Some(proposal), Some(msg), true, true);
    }
    build_adm(case, draft, mode, start, true, true, AdmissionStatus::Admitted, "passed SpecFrame non-vacuity (Z3 + Varisat) and separating-witness checks".into(), Some(proposal), None, true, true)
}

fn check_source_contradiction_session(prose: &str, z3: &mut Z3Session) -> Option<String> {
    let lower = prose.to_ascii_lowercase();
    if lower.contains(" or ") && !lower.contains(" and ") && !lower.contains(" while ") {
        return None;
    }
    let atoms = extract_surface_atoms_for_audit(prose);
    for (i, a) in atoms.iter().enumerate() {
        for b in atoms.iter().skip(i + 1) {
            if a.var != b.var { continue; }
            let conj = format!("(and {} {})", a.to_smt2(), b.to_smt2());
            if !z3.check_reachable(&conj).unwrap_or(true) {
                return Some(format!("ContradictionWitness: incompatible ({} {} {}) and ({} {} {})", a.var, a.op.as_str(), a.val, b.var, b.op.as_str(), b.val));
            }
        }
    }
    None
}

fn check_scope_ambiguity_session(prose: &str, z3: &mut Z3Session) -> Option<String> {
    let (p1, p2) = find_scope_ambiguity_pair(prose)?;
    let spec = build_diff_smt_spec(&p1, &p2);
    let (rep, _, _) = z3.verify_diff_with_models(
        FrameVersion::v1(1), (p1.content_digest(), p2.content_digest()), &spec,
        eval_domain, |obs| p1.eval_spec(obs), |obs| p2.eval_spec(obs),
    ).ok()?;
    if rep.diff_class == DiffClass::Equivalent { return None; }
    let w = match (&rep.q_plus, &rep.q_minus) {
        (DirectionOutcome::ReplayedSat { witness }, _) | (_, DirectionOutcome::ReplayedSat { witness }) => String::from_utf8_lossy(witness).into_owned(),
        _ => format!("{:?}", rep.diff_class),
    };
    Some(format!("AmbiguityWitness(diff={:?}, u*={w})", rep.diff_class))
}
