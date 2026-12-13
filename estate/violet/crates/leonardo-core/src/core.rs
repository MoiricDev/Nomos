//! Step-wise Sans-I/O cognitive core, ordering interface, and fenced authority checks.

use serde::{Deserialize, Serialize};

use crate::canonical::ContentDigest;
use crate::frames::{AuthorityFields, CommitFence, FrameVersion, ProposalFrame, SpecDiffReport, SpecFrame};
use crate::graph::CanonicalStateGraph;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnknownReason {
    DeadlineExhausted,
    UnsupportedTheory,
    StalePremise,
    AmbiguousSource,
    SolverError,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViolationKind {
    AuthorityViolation,
    StaleFence,
    InvariantBreach,
    CounterexampleWitness,
    VacuityFailure,
    DoubleSpendMerge,
    NonReflectedObservable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ViolationReport {
    pub kind: ViolationKind,
    pub message: String,
    pub offending_node: Option<String>,
    pub witness_payload: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum VerificationOutcome {
    CertifiedSat {
        witness_digest: ContentDigest,
        lifted_summary: String,
    },
    CertifiedUnsat {
        proof_digest: ContentDigest,
        core_size: usize,
    },
    Refuted {
        report: ViolationReport,
    },
    Unknown {
        reason: UnknownReason,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OrderDecision {
    pub ordered_choices: Vec<String>,
    pub policy_tag: String,
}

pub use crate::fencing::{
    FixedAuthority, FixedFence, validate_commit_fence, validate_proposal_authority,
};

/// Pure Sans-I/O ordering hook. May permute legal continuations; holds zero writer authority.
pub trait AlternativeOrderer {
    fn order_alternatives(
        &self,
        graph: &CanonicalStateGraph,
        spec: &SpecFrame,
        choices: &[String],
    ) -> OrderDecision;
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SpecAmendment {
    pub actor_key: String,
    pub new_spec: SpecFrame,
    pub new_lowering_registry_digest: ContentDigest,
    pub new_gate_policy_digest: ContentDigest,
    pub diff_report: SpecDiffReport,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CoreEvent {
    Propose {
        proposal: Box<ProposalFrame>,
        outcome: VerificationOutcome,
        spend_delta: u64,
    },
    AmendSpec {
        fence: CommitFence,
        amendment: Box<SpecAmendment>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CoreState {
    pub version: FrameVersion,
    pub authority: AuthorityFields,
    pub head_digest: ContentDigest,
    pub graph: CanonicalStateGraph,
    pub budget_cap: u64,
    pub spent_budget: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CoreStepOutput {
    pub next_state: CoreState,
    pub event_digest: ContentDigest,
    pub preserved_authority: bool,
}

/// Pure Sans-I/O transition reducer enforcing frame fencing and authority preservation.
pub struct CognitiveCore;

impl CognitiveCore {
    pub fn step(state: &CoreState, event: &CoreEvent) -> Result<CoreStepOutput, ViolationReport> {
        match event {
            CoreEvent::Propose {
                proposal,
                outcome,
                spend_delta,
            } => Self::apply_proposal(state, proposal, outcome, *spend_delta),
            CoreEvent::AmendSpec { fence, amendment } => {
                Self::apply_amendment(state, fence, amendment)
            }
        }
    }

    fn apply_proposal(
        state: &CoreState,
        proposal: &ProposalFrame,
        outcome: &VerificationOutcome,
        spend_delta: u64,
    ) -> Result<CoreStepOutput, ViolationReport> {
        if proposal.version != state.version
            || proposal.expected_spec_root != state.authority.spec_root
            || proposal.expected_frame_heads != vec![state.head_digest]
        {
            return Err(ViolationReport {
                kind: ViolationKind::StaleFence,
                message: "proposal fence disagrees with active version, spec root, or head".into(),
                offending_node: None,
                witness_payload: None,
            });
        }
        if let VerificationOutcome::Refuted { report } = outcome {
            return Err(report.clone());
        }
        let next_spent = state
            .spent_budget
            .checked_add(spend_delta)
            .filter(|&total| total <= state.budget_cap)
            .ok_or_else(|| ViolationReport {
                kind: ViolationKind::InvariantBreach,
                message: "proposal exhausts remaining history budget".into(),
                offending_node: None,
                witness_payload: None,
            })?;
        let next_head = proposal.digest();
        let next_state = CoreState {
            version: state.version,
            authority: state.authority.clone(),
            head_digest: next_head,
            graph: state.graph.clone(),
            budget_cap: state.budget_cap,
            spent_budget: next_spent,
        };
        debug_assert_eq!(next_state.authority, state.authority);
        Ok(CoreStepOutput {
            next_state,
            event_digest: next_head,
            preserved_authority: true,
        })
    }

    fn apply_amendment(
        state: &CoreState,
        fence: &CommitFence,
        amendment: &SpecAmendment,
    ) -> Result<CoreStepOutput, ViolationReport> {
        if fence.expected_version != state.version
            || fence.expected_spec_root != state.authority.spec_root
            || fence.expected_parents != vec![state.head_digest]
        {
            return Err(ViolationReport {
                kind: ViolationKind::StaleFence,
                message: "amendment fence disagrees with current version, spec root, or head".into(),
                offending_node: None,
                witness_payload: None,
            });
        }
        if !state
            .authority
            .authorizing_keys
            .iter()
            .any(|k| k == &amendment.actor_key)
        {
            return Err(ViolationReport {
                kind: ViolationKind::AuthorityViolation,
                message: "amendment actor is outside authorizing_keys".into(),
                offending_node: None,
                witness_payload: None,
            });
        }
        let new_spec_root = amendment.new_spec.digest();
        if amendment.diff_report.old_spec_root != state.authority.spec_root
            || amendment.diff_report.new_spec_root != new_spec_root
            || !amendment.diff_report.non_vacuous
        {
            return Err(ViolationReport {
                kind: ViolationKind::VacuityFailure,
                message: "spec amendment lacks valid non-vacuous differential report".into(),
                offending_node: None,
                witness_payload: None,
            });
        }
        if amendment.new_spec.version.epoch <= state.version.epoch {
            return Err(ViolationReport {
                kind: ViolationKind::StaleFence,
                message: "amendment epoch must strictly advance".into(),
                offending_node: None,
                witness_payload: None,
            });
        }
        let next_authority = AuthorityFields {
            spec_root: new_spec_root,
            authorizing_keys: amendment.new_spec.amendment_authority.clone(),
            lowering_registry_digest: amendment.new_lowering_registry_digest,
            gate_policy_digest: amendment.new_gate_policy_digest,
        };
        let event_digest = amendment.diff_report.digest();
        let next_state = CoreState {
            version: amendment.new_spec.version,
            authority: next_authority,
            head_digest: event_digest,
            graph: state.graph.clone(),
            budget_cap: state.budget_cap,
            spent_budget: state.spent_budget,
        };
        Ok(CoreStepOutput {
            next_state,
            event_digest,
            preserved_authority: false,
        })
    }
}
