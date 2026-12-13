//! Study X-37 Contrastive `(Accept, ViolationReport)` Flywheel engine.
//!
//! Uses the live Z3 + Varisat `Separating-Witness + SpecFrame Non-Vacuity` gate (`admit_draft`)
//! for BOTH:
//! 1. Runtime tick-to-tick `ViolationReport` feedback (`gate_check_proposal`, strictly public-only).
//! 2. Strictly disjoint `Split::Train` (`N = 512`) flywheel dataset synthesis (`build_train_flywheel`).

mod dataset;
mod dataset_v2;
mod dataset_v3;

pub use dataset::{
    FlywheelAcceptExample, FlywheelContrastivePair, OverlapAudit, TrainFlywheelDataset,
    build_train_flywheel,
};
pub use dataset_v2::build_train_flywheel_v2;
pub use dataset_v3::build_train_flywheel_v3;

use leonardo_verify::z3_adapter::Z3Adapter;
use serde::{Deserialize, Serialize};

use crate::admission::{AdmissionMode, AdmissionStatus, admit_draft};
use crate::b0_lexical::FrozenDraft;
use crate::benchmark::PublicPromptCase;
use crate::cir::CirProposal;

/// Structured verdict returned by the live Z3 + Varisat `Witness` gate on a single draft.
/// Derived strictly from public inputs (`PublicPromptCase` + candidate `raw_output`), zero gold access.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ViolationReport {
    pub admitted: bool,
    pub syntax_valid: bool,
    pub status: AdmissionStatus,
    pub code: String,
    pub detail: String,
    pub separating_witness: Option<String>,
    pub varisat_checked: bool,
    pub z3_checked: bool,
    pub admission_latency_ms: f64,
    pub repair_hint: String,
    pub parsed_proposal: Option<CirProposal>,
}

fn classify_violation(status: &AdmissionStatus, detail: &str) -> (&'static str, &'static str) {
    match status {
        AdmissionStatus::Admitted => (
            "ADMITTED",
            "Proposal passed SpecFrame non-vacuity and separating-witness checks.",
        ),
        AdmissionStatus::AbstainedByModel => (
            "ABSTAINED_BY_MODEL",
            "Candidate abstained. Keep abstention only if the rule is truly contradictory or ambiguous; otherwise emit status:\"ground\".",
        ),
        AdmissionStatus::RejectedSyntax => (
            "REJECTED_SYNTAX",
            "Invalid CirProposal JSON or out-of-domain value (role_level 0..5; risk_score/load_pct/quota_used 0..100; bools op '==' val 0 or 1). Emit valid compact CirProposal JSON.",
        ),
        AdmissionStatus::RejectedNonVacuity => {
            if detail.contains("vacuously true") {
                (
                    "REJECTED_NON_VACUITY_VACUOUS_RULE",
                    "SpecFrame non-vacuity failed: rule is vacuously true given precondition (often from duplicating rule_dnf into precondition). For unconditional rules set precondition:[] and put constraints ONLY in rule_dnf.",
                )
            } else if detail.contains("precondition is unsatisfiable") {
                (
                    "REJECTED_NON_VACUITY_PRE_UNSAT",
                    "SpecFrame non-vacuity failed: precondition is unsatisfiable on D(u). If the source states an impossible premise, output {\"status\":\"abstain_contradiction\",\"precondition\":[],\"rule_dnf\":[]}; otherwise remove conflicting atoms.",
                )
            } else {
                (
                    "REJECTED_NON_VACUITY_POS_UNSAT",
                    "SpecFrame non-vacuity failed: precondition /\\ rule_dnf is unsatisfiable on D(u). If the source requires contradictory conditions, output {\"status\":\"abstain_contradiction\",\"precondition\":[],\"rule_dnf\":[]}; otherwise fix conflicting atoms.",
                )
            }
        }
        AdmissionStatus::RejectedContradictionWitness => (
            "REJECTED_CONTRADICTION_WITNESS",
            "Z3+Varisat proved contradictory constraints in the source prose. Output {\"status\":\"abstain_contradiction\",\"precondition\":[],\"rule_dnf\":[]}.",
        ),
        AdmissionStatus::UnknownAmbiguityWitness => {
            if detail.contains("competing syntactic groupings") {
                (
                    "UNKNOWN_AMBIGUITY_SCOPE_WITNESS",
                    "Z3+Varisat produced a separating witness for unparenthesized A or B and C / A and B or C precedence ambiguity. Output {\"status\":\"abstain_ambiguous\",\"precondition\":[],\"rule_dnf\":[]}.",
                )
            } else {
                (
                    "UNKNOWN_AMBIGUITY_UNGROUNDED_NUM",
                    "Numeric threshold is ungrounded or missing in the source prose. Use only thresholds stated in the prose, or if the rule is vague/missing numbers output {\"status\":\"abstain_ambiguous\",\"precondition\":[],\"rule_dnf\":[]}.",
                )
            }
        }
        AdmissionStatus::RejectedTimeoutOrError => (
            "REJECTED_TIMEOUT_OR_ERROR",
            "Draft generation timed out or failed; emit compact single-line CirProposal JSON.",
        ),
    }
}

/// Evaluate one candidate raw output through the live Z3 + Varisat `Witness` gate.
pub fn gate_check_proposal(
    case: &PublicPromptCase,
    raw_output: &str,
    model_id: &str,
    decoding_mode: &str,
    latency_ms: f64,
    z3: &Z3Adapter,
) -> ViolationReport {
    let draft = FrozenDraft {
        cluster_id: case.cluster_id.clone(),
        model_id: model_id.to_string(),
        decoding_mode: decoding_mode.to_string(),
        raw_output: raw_output.to_string(),
        latency_ms,
        prompt_tokens: None,
        completion_tokens: None,
        error: None,
        ticks: None,
    };
    let adm = admit_draft(case, &draft, AdmissionMode::Witness, z3);
    let (code, hint) = classify_violation(&adm.status, &adm.detail);
    ViolationReport {
        admitted: adm.admitted,
        syntax_valid: adm.syntax_valid,
        status: adm.status,
        code: code.to_string(),
        detail: adm.detail,
        separating_witness: adm.separating_witness,
        varisat_checked: adm.varisat_checked,
        z3_checked: adm.z3_checked,
        admission_latency_ms: adm.admission_latency_ms,
        repair_hint: hint.to_string(),
        parsed_proposal: adm.parsed_proposal,
    }
}

/// Canonical multi-tick repair prompt shared identically between training flywheel and runtime `K=3`.
pub fn format_repair_prompt(rejected_json: &str, report: &ViolationReport) -> String {
    let wit = report
        .separating_witness
        .as_deref()
        .map(|w| format!("\nSeparatingWitness: {w}"))
        .unwrap_or_default();
    format!(
        "Gate ViolationReport on your previous draft:\n\
PreviousDraft: {rejected_json}\n\
Code: {}\n\
Detail: {}{wit}\n\
Hint: {}\n\
Repair the specification and output ONLY the corrected compact CirProposal JSON:",
        report.code, report.detail, report.repair_hint
    )
}
