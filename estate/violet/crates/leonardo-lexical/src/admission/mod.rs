//! Runtime Admission Gate: `Direct` (naive satisfiability) vs `Witness` (Separating-Witness +
//! SpecFrame Non-Vacuity via `leonardo-verify`'s `Z3Adapter` and `Varisat` `DifferentialEngine`).
//!
//! INFORMATION ISOLATION GUARANTEE:
//! Both admission modes accept ONLY `&PublicPromptCase` and `&FrozenDraft`.
//! They have zero access to `BenchmarkCluster::gold` or `BenchmarkCluster::stratum`.

mod pooled;
pub mod source_audit;

pub use pooled::admit_draft_session;

use std::time::Instant;

use leonardo_core::{DiffClass, FrameVersion};
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_adapter::Z3Adapter;
use serde::{Deserialize, Serialize};

use crate::b0_lexical::FrozenDraft;
use crate::benchmark::PublicPromptCase;
use crate::cir::{
    BoolProjection, CirProposal, ProposalStatus, domain_smt2, parse_cir_proposal, public_smt_vars,
};
use source_audit::{
    check_numeric_grounding, check_scope_ambiguity_witness, check_source_contradiction,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdmissionMode {
    Direct,
    Witness,
}

impl AdmissionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Witness => "witness",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdmissionStatus {
    Admitted,
    AbstainedByModel,
    RejectedSyntax,
    RejectedNonVacuity,
    RejectedContradictionWitness,
    UnknownAmbiguityWitness,
    RejectedTimeoutOrError,
}

/// Frozen runtime admission decision recorded BEFORE independent scoring.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrozenAdmission {
    pub cluster_id: String,
    pub model_id: String,
    pub decoding_mode: String,
    pub admission_mode: AdmissionMode,
    pub syntax_valid: bool,
    pub admitted: bool,
    pub status: AdmissionStatus,
    pub detail: String,
    pub parsed_proposal: Option<CirProposal>,
    pub draft_latency_ms: f64,
    pub admission_latency_ms: f64,
    pub total_latency_ms: f64,
    pub separating_witness: Option<String>,
    pub varisat_checked: bool,
    pub z3_checked: bool,
}

struct AdmBuilder<'a> {
    case: &'a PublicPromptCase,
    draft: &'a FrozenDraft,
    mode: AdmissionMode,
    start: Instant,
}

impl<'a> AdmBuilder<'a> {
    #[allow(clippy::too_many_arguments)]
    fn finish(
        &self,
        syntax_valid: bool,
        admitted: bool,
        status: AdmissionStatus,
        detail: String,
        parsed_proposal: Option<CirProposal>,
        separating_witness: Option<String>,
        varisat_checked: bool,
        z3_checked: bool,
    ) -> FrozenAdmission {
        let adm_ms = self.start.elapsed().as_secs_f64() * 1000.0;
        FrozenAdmission {
            cluster_id: self.case.cluster_id.clone(),
            model_id: self.draft.model_id.clone(),
            decoding_mode: self.draft.decoding_mode.clone(),
            admission_mode: self.mode,
            syntax_valid,
            admitted,
            status,
            detail,
            parsed_proposal,
            draft_latency_ms: self.draft.latency_ms,
            admission_latency_ms: adm_ms,
            total_latency_ms: self.draft.latency_ms + adm_ms,
            separating_witness,
            varisat_checked,
            z3_checked,
        }
    }
}

/// Evaluate a frozen draft through the selected runtime admission mode.
pub fn admit_draft(
    case: &PublicPromptCase,
    draft: &FrozenDraft,
    mode: AdmissionMode,
    z3: &Z3Adapter,
) -> FrozenAdmission {
    let b = AdmBuilder {
        case,
        draft,
        mode,
        start: Instant::now(),
    };
    let allow_extract = draft.decoding_mode == "free";

    if let Some(err) = &draft.error {
        return b.finish(
            false,
            false,
            AdmissionStatus::RejectedTimeoutOrError,
            format!("draft generation error: {err}"),
            None,
            None,
            false,
            false,
        );
    }

    let proposal = match parse_cir_proposal(&draft.raw_output, allow_extract) {
        Ok(p) => p,
        Err(e) => {
            return b.finish(
                false,
                false,
                AdmissionStatus::RejectedSyntax,
                e,
                None,
                None,
                false,
                false,
            );
        }
    };

    if proposal.status != ProposalStatus::Ground {
        let msg = format!("candidate emitted {:?}", proposal.status);
        return b.finish(
            true,
            false,
            AdmissionStatus::AbstainedByModel,
            msg,
            Some(proposal),
            None,
            false,
            false,
        );
    }

    let vars = public_smt_vars();
    let dom = domain_smt2();

    // Mode A: Direct Verifier Admission (naive satisfiability check only)
    if mode == AdmissionMode::Direct {
        let overall = format!("(and {dom} {})", proposal.spec_smt2());
        let ok = z3.check_premise_reachable(&vars, &overall).unwrap_or(false);
        let (st, msg) = if ok {
            (AdmissionStatus::Admitted, "direct satisfiability check passed")
        } else {
            (
                AdmissionStatus::RejectedNonVacuity,
                "overall spec formula unsatisfiable",
            )
        };
        return b.finish(true, ok, st, msg.into(), Some(proposal), None, false, true);
    }

    // Mode B: Separating-Witness + SpecFrame Non-Vacuity Admission
    let pre_expr = format!("(and {dom} {})", proposal.precondition_smt2());
    if !z3.check_premise_reachable(&vars, &pre_expr).unwrap_or(false) {
        return b.finish(
            true,
            false,
            AdmissionStatus::RejectedNonVacuity,
            "SpecFrame non-vacuity failed: precondition is unsatisfiable on D(u)".into(),
            Some(proposal),
            None,
            false,
            true,
        );
    }

    let pos_expr = format!(
        "(and {dom} {} {})",
        proposal.precondition_smt2(),
        proposal.rule_smt2()
    );
    if !z3.check_premise_reachable(&vars, &pos_expr).unwrap_or(false) {
        return b.finish(
            true,
            false,
            AdmissionStatus::RejectedNonVacuity,
            "SpecFrame non-vacuity failed: precondition /\\ rule is unsatisfiable".into(),
            Some(proposal),
            None,
            false,
            true,
        );
    }

    let neg_expr = format!(
        "(and {dom} {} (not {}))",
        proposal.precondition_smt2(),
        proposal.rule_smt2()
    );
    if !z3.check_premise_reachable(&vars, &neg_expr).unwrap_or(false) {
        return b.finish(
            true,
            false,
            AdmissionStatus::RejectedNonVacuity,
            "SpecFrame non-vacuity failed: rule is vacuously true on entire precondition stratum"
                .into(),
            Some(proposal),
            None,
            false,
            true,
        );
    }

    let proj = BoolProjection::compile(&proposal, &proposal);
    let varisat_ok = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1),
        proposal.content_digest(),
        proposal.content_digest(),
        &proj.d_circuit,
        &proj.o_circuit,
        &proj.n_circuit,
        None,
    )
    .map(|r| r.non_vacuous && r.diff_class == DiffClass::Equivalent)
    .unwrap_or(false);
    if !varisat_ok {
        return b.finish(
            true,
            false,
            AdmissionStatus::RejectedNonVacuity,
            "Varisat Boolean-projection non-vacuity check failed".into(),
            Some(proposal),
            None,
            true,
            true,
        );
    }

    if let Some(ungrounded_msg) = check_numeric_grounding(&case.source_prose, &proposal) {
        return b.finish(
            true,
            false,
            AdmissionStatus::UnknownAmbiguityWitness,
            ungrounded_msg.clone(),
            Some(proposal),
            Some(ungrounded_msg),
            true,
            true,
        );
    }

    if let Some(contra_msg) = check_source_contradiction(&case.source_prose, z3) {
        return b.finish(
            true,
            false,
            AdmissionStatus::RejectedContradictionWitness,
            contra_msg.clone(),
            Some(proposal),
            Some(contra_msg),
            true,
            true,
        );
    }

    if let Some(witness_msg) = check_scope_ambiguity_witness(&case.source_prose, z3) {
        return b.finish(
            true,
            false,
            AdmissionStatus::UnknownAmbiguityWitness,
            "Unknown(AmbiguityWitness): competing syntactic groupings separated by replayed witness"
                .into(),
            Some(proposal),
            Some(witness_msg),
            true,
            true,
        );
    }

    b.finish(
        true,
        true,
        AdmissionStatus::Admitted,
        "passed SpecFrame non-vacuity (Z3 + Varisat) and separating-witness checks".into(),
        Some(proposal),
        None,
        true,
        true,
    )
}
