//! Pure Sans-I/O types, canonical digests, state graphs, and authority invariants for Leonardo.
#![forbid(unsafe_code)]

pub mod canonical;
pub mod core;
pub mod fencing;
pub mod frames;
pub mod graph;
pub mod graph_hash;
pub mod kani_proofs;

pub use canonical::{
    CANONICAL_ENCODING_VERSION, CanonicalHasher, ContentDigest, canonical_json_bytes,
    canonical_json_string,
};
pub use core::{
    AlternativeOrderer, CognitiveCore, CoreEvent, CoreState, CoreStepOutput, OrderDecision,
    SpecAmendment, UnknownReason, VerificationOutcome, ViolationKind, ViolationReport,
};
pub use fencing::{
    FixedAuthority, FixedFence, validate_commit_fence, validate_proposal_authority,
};
pub use frames::{
    AuthorityFields, CommitFence, DiffClass, DirectionOutcome, FrameVersion, LoweringBinding,
    OverflowSemantics, ProposalFrame, PublicVarMapping, QueryOutcome, SpecDiffReport, SpecFrame,
    classify_diff_outcomes,
};
pub use graph::{
    Assertion, CanonicalStateGraph, ConstraintKind, ConstraintSpec, EdgeRole, NodeId, NodeRole,
    StateEdge, StateVertex,
};
