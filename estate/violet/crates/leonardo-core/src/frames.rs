//! Content-addressed protocol frames and differential classification.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::canonical::{CANONICAL_ENCODING_VERSION, CanonicalEncode, CanonicalHasher, ContentDigest};

/// Schema, encoding, and epoch version attached to every protocol frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct FrameVersion {
    pub schema_version: u32,
    pub encoding_version: u32,
    pub epoch: u64,
}

impl FrameVersion {
    pub const fn v1(epoch: u64) -> Self {
        Self {
            schema_version: 1,
            encoding_version: CANONICAL_ENCODING_VERSION,
            epoch,
        }
    }

    pub fn encode_into(&self, hasher: &mut CanonicalHasher) {
        hasher.update_u32(self.schema_version);
        hasher.update_u32(self.encoding_version);
        hasher.update_u64(self.epoch);
    }
}

/// Authority fields immutable across ordinary candidate proposals.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AuthorityFields {
    pub spec_root: ContentDigest,
    pub authorizing_keys: Vec<String>,
    pub lowering_registry_digest: ContentDigest,
    pub gate_policy_digest: ContentDigest,
}

/// Optimistic concurrency fence pinning expected heads, spec root, and version.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CommitFence {
    pub expected_version: FrameVersion,
    pub expected_spec_root: ContentDigest,
    pub expected_parents: Vec<ContentDigest>,
}

/// Integer overflow semantics pinned per public lowered variable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverflowSemantics {
    Boolean,
    Wrap,
    Checked,
    UnboundedInt,
}

/// Public variable mapping entry pinned inside a `LoweringBinding`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PublicVarMapping {
    pub name: String,
    pub var_id: u32,
    pub positive_polarity: bool,
    pub width_bits: u16,
    pub overflow: OverflowSemantics,
}

impl CanonicalEncode for PublicVarMapping {
    fn encode_into(&self, hasher: &mut CanonicalHasher) {
        hasher.update_str(&self.name);
        hasher.update_u32(self.var_id);
        hasher.update_bool(self.positive_polarity);
        hasher.update_u16(self.width_bits);
        hasher.update_u32(match self.overflow {
            OverflowSemantics::Boolean => 0,
            OverflowSemantics::Wrap => 1,
            OverflowSemantics::Checked => 2,
            OverflowSemantics::UnboundedInt => 3,
        });
    }
}

/// Authoritative specification frame whose digest governs admissibility.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SpecFrame {
    pub version: FrameVersion,
    pub predecessor_spec_roots: Vec<ContentDigest>,
    pub public_sorts: Vec<String>,
    pub observation_map: BTreeMap<String, String>,
    pub source_authority: String,
    pub source_scope: String,
    pub reachable_domain_def: String,
    pub preconditions: Vec<String>,
    pub postconditions: Vec<String>,
    pub invariants: Vec<String>,
    pub expected_theorem_types: Vec<String>,
    pub lowering_policy: String,
    pub checker_policy: String,
    pub axiom_policy: Vec<String>,
    pub amendment_authority: Vec<String>,
}

impl SpecFrame {
    /// Compute the domain-separated canonical SHA-256 identity of this spec frame.
    pub fn digest(&self) -> ContentDigest {
        let mut h = CanonicalHasher::new("leonardo.spec_frame", self.version.encoding_version);
        self.version.encode_into(&mut h);
        h.update_slice(&self.predecessor_spec_roots);
        h.update_slice(&self.public_sorts);
        h.update_str_map(&self.observation_map);
        h.update_str(&self.source_authority);
        h.update_str(&self.source_scope);
        h.update_str(&self.reachable_domain_def);
        h.update_slice(&self.preconditions);
        h.update_slice(&self.postconditions);
        h.update_slice(&self.invariants);
        h.update_slice(&self.expected_theorem_types);
        h.update_str(&self.lowering_policy);
        h.update_str(&self.checker_policy);
        h.update_slice(&self.axiom_policy);
        h.update_slice(&self.amendment_authority);
        h.finish()
    }
}

/// Untrusted candidate proposal decoded strictly as data without writer authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProposalFrame {
    pub version: FrameVersion,
    pub problem_digest: ContentDigest,
    pub source_digest: ContentDigest,
    pub expected_frame_heads: Vec<ContentDigest>,
    pub expected_spec_root: ContentDigest,
    pub action_bytes: Vec<u8>,
    pub declared_input_ids: Vec<String>,
    pub declared_evidence_ids: Vec<String>,
    pub proposed_observable: String,
    pub certificate_bytes: Option<Vec<u8>>,
}

impl ProposalFrame {
    pub fn digest(&self) -> ContentDigest {
        let mut h = CanonicalHasher::new("leonardo.proposal_frame", self.version.encoding_version);
        self.version.encode_into(&mut h);
        h.update_digest(&self.problem_digest);
        h.update_digest(&self.source_digest);
        h.update_slice(&self.expected_frame_heads);
        h.update_digest(&self.expected_spec_root);
        h.update_bytes(&self.action_bytes);
        h.update_slice(&self.declared_input_ids);
        h.update_slice(&self.declared_evidence_ids);
        h.update_str(&self.proposed_observable);
        match &self.certificate_bytes {
            None => h.update_bool(false),
            Some(bytes) => { h.update_bool(true); h.update_bytes(bytes); }
        }
        h.finish()
    }
}

/// Complete binding between specification observables and lowered solver queries.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LoweringBinding {
    pub version: FrameVersion,
    pub spec_root: ContentDigest,
    pub source_root: ContentDigest,
    pub cir_schema_digest: ContentDigest,
    pub cir_instance_digest: ContentDigest,
    pub compiler_revision: String,
    pub compiler_executable_digest: ContentDigest,
    pub public_var_map: Vec<PublicVarMapping>,
    pub auxiliary_namespace: String,
    pub projection_map: BTreeMap<String, u32>,
    pub query_digest: ContentDigest,
    pub assumptions_digest: ContentDigest,
    pub checker_id: String,
    pub proof_format: String,
}

impl LoweringBinding {
    pub fn digest(&self) -> ContentDigest {
        let mut h = CanonicalHasher::new("leonardo.lowering_binding", self.version.encoding_version);
        self.version.encode_into(&mut h);
        h.update_digest(&self.spec_root);
        h.update_digest(&self.source_root);
        h.update_digest(&self.cir_schema_digest);
        h.update_digest(&self.cir_instance_digest);
        h.update_str(&self.compiler_revision);
        h.update_digest(&self.compiler_executable_digest);
        h.update_slice(&self.public_var_map);
        h.update_str(&self.auxiliary_namespace);
        h.update_str_u32_map(&self.projection_map);
        h.update_digest(&self.query_digest);
        h.update_digest(&self.assumptions_digest);
        h.update_str(&self.checker_id);
        h.update_str(&self.proof_format);
        h.finish()
    }
}

/// Finite outcome status of a single directional query (`Q+` or `Q-`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueryOutcome {
    CheckedUnsat,
    ReplayedSat,
    Unknown,
}

/// Directional query outcome carrying optional replayed witness or reason.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DirectionOutcome {
    CheckedUnsat { proof_digest: ContentDigest },
    ReplayedSat { witness: Vec<u8> },
    Unknown { reason: String },
}

impl DirectionOutcome {
    pub fn as_query_outcome(&self) -> QueryOutcome {
        match self {
            Self::CheckedUnsat { .. } => QueryOutcome::CheckedUnsat,
            Self::ReplayedSat { .. } => QueryOutcome::ReplayedSat,
            Self::Unknown { .. } => QueryOutcome::Unknown,
        }
    }
}

/// Classification of new specification relative to old on the frozen domain `D`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiffClass {
    Equivalent,
    StrictRefinement,
    StrictRelaxation,
    Incomparable,
    Partial {
        newly_admitted: QueryOutcome,
        newly_excluded: QueryOutcome,
    },
}

/// Classify `(Q+, Q-)` outcomes into the behavioral inclusion lattice.
///
/// `Unknown` never receives a lattice position; partial evidence is retained explicitly.
pub const fn classify_diff_outcomes(q_plus: QueryOutcome, q_minus: QueryOutcome) -> DiffClass {
    match (q_plus, q_minus) {
        (QueryOutcome::CheckedUnsat, QueryOutcome::CheckedUnsat) => DiffClass::Equivalent,
        (QueryOutcome::CheckedUnsat, QueryOutcome::ReplayedSat) => DiffClass::StrictRefinement,
        (QueryOutcome::ReplayedSat, QueryOutcome::CheckedUnsat) => DiffClass::StrictRelaxation,
        (QueryOutcome::ReplayedSat, QueryOutcome::ReplayedSat) => DiffClass::Incomparable,
        _ => DiffClass::Partial {
            newly_admitted: q_plus,
            newly_excluded: q_minus,
        },
    }
}

/// Complete differential witness report for a spec mutation ceremony.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SpecDiffReport {
    pub version: FrameVersion,
    pub old_spec_root: ContentDigest,
    pub new_spec_root: ContentDigest,
    pub domain_digest: ContentDigest,
    pub q_plus_query_digest: ContentDigest,
    pub q_minus_query_digest: ContentDigest,
    pub q_plus: DirectionOutcome,
    pub q_minus: DirectionOutcome,
    pub diff_class: DiffClass,
    pub non_vacuous: bool,
    pub required_inputs_inhabited: bool,
    pub compatibility_impact: String,
    pub reviewer_decision: String,
}

impl SpecDiffReport {
    pub fn digest(&self) -> ContentDigest {
        let mut h = CanonicalHasher::new("leonardo.spec_diff_report", self.version.encoding_version);
        self.version.encode_into(&mut h);
        h.update_digest(&self.old_spec_root);
        h.update_digest(&self.new_spec_root);
        h.update_digest(&self.domain_digest);
        h.update_digest(&self.q_plus_query_digest);
        h.update_digest(&self.q_minus_query_digest);
        h.update_u32(outcome_code(self.q_plus.as_query_outcome()));
        h.update_u32(outcome_code(self.q_minus.as_query_outcome()));
        h.update_bool(self.non_vacuous);
        h.update_bool(self.required_inputs_inhabited);
        h.update_str(&self.compatibility_impact);
        h.update_str(&self.reviewer_decision);
        h.finish()
    }
}
const fn outcome_code(o: QueryOutcome) -> u32 {
    match o { QueryOutcome::CheckedUnsat => 0, QueryOutcome::ReplayedSat => 1, QueryOutcome::Unknown => 2 }
}
