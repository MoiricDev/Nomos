//! Shared domain types, bitemporal interval arithmetic, and admission policies for Study X-42.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{VerifyError, VerifyResult};

/// Hard visible context read budget per query (4 KiB, Charter / PI ruling).
pub const MAX_VISIBLE_READ_BYTES: usize = 4_096;

/// Hard durable maintained state budget per episode (32 KiB, Charter / PI ruling).
pub const MAX_DURABLE_STATE_BYTES: usize = 32_768;

/// Default schema-preserving encoder tag for representation-drift invariance checks.
pub const DEFAULT_ENCODER_HASH: &str = "enc-v1";

/// Epistemic status separating hypothetical/simulated events from grounded assertions.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum EpistemicStatus {
    Observed,
    Admitted,
    Imagined,
}

impl EpistemicStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observed => "Observed",
            Self::Admitted => "Admitted",
            Self::Imagined => "Imagined",
        }
    }

    pub fn parse(raw: &str) -> VerifyResult<Self> {
        match raw {
            "Observed" => Ok(Self::Observed),
            "Admitted" => Ok(Self::Admitted),
            "Imagined" => Ok(Self::Imagined),
            other => Err(VerifyError::InvalidInput(format!(
                "unknown epistemic status: {other}"
            ))),
        }
    }

    pub fn is_grounded(self) -> bool {
        matches!(self, Self::Observed | Self::Admitted)
    }
}

/// Half-open clock interval `[start, end)` where `end = None` denotes `+infinity`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ClockInterval {
    pub start: i64,
    pub end: Option<i64>,
}

impl ClockInterval {
    pub fn open_from(start: i64) -> Self {
        Self { start, end: None }
    }

    pub fn bounded(start: i64, end: Option<i64>) -> VerifyResult<Self> {
        if let Some(hi) = end
            && hi <= start
        {
            return Err(VerifyError::InvalidInput(format!(
                "invalid half-open interval [{start}, {hi})"
            )));
        }
        Ok(Self { start, end })
    }

    pub fn contains(self, tick: i64) -> bool {
        tick >= self.start && self.end.is_none_or(|hi| tick < hi)
    }
}

/// Hard authority gate constraining which sources may mutate each relation.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AuthorityPolicy {
    pub relation_authorities: BTreeMap<String, BTreeSet<String>>,
    pub global_trusted: BTreeSet<String>,
}

impl AuthorityPolicy {
    pub fn with_trusted<I, S>(trusted: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            relation_authorities: BTreeMap::new(),
            global_trusted: trusted.into_iter().map(Into::into).collect(),
        }
    }

    pub fn allow_for_relation(&mut self, relation: impl Into<String>, key: impl Into<String>) {
        self.relation_authorities
            .entry(relation.into())
            .or_default()
            .insert(key.into());
    }

    pub fn is_authorized(&self, relation: &str, authority_key: &str) -> bool {
        if let Some(specific) = self.relation_authorities.get(relation) {
            specific.contains(authority_key)
        } else {
            self.global_trusted.contains(authority_key)
        }
    }
}

/// Validate identifier fields embedded inside SQLite state strings.
pub fn validate_identifier(name: &str, field: &str) -> VerifyResult<()> {
    if name.is_empty() || name.contains('\n') || name.contains('\r') {
        return Err(VerifyError::InvalidInput(format!(
            "invalid {field}: must be non-empty and single-line"
        )));
    }
    Ok(())
}

/// Versioned factual assertion with separate valid-time and transaction-time clocks.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AssertionRecord {
    pub seq: i64,
    pub version_id: String,
    pub assertion_id: String,
    pub relation: String,
    pub subject: String,
    pub value: String,
    pub valid: ClockInterval,
    pub tx: ClockInterval,
    pub status: EpistemicStatus,
    pub authority_key: String,
    pub evidence_ref: String,
    pub encoder_hash: String,
}

/// Versioned disjunctive support group (`premises = []` means explicit `[[]]` foundation).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SupportGroupRecord {
    pub seq: i64,
    pub version_id: String,
    pub group_id: String,
    pub target_id: String,
    pub rationale: String,
    pub premises: Vec<String>,
    pub valid: ClockInterval,
    pub tx: ClockInterval,
    pub status: EpistemicStatus,
    pub authority_key: String,
}

/// Versioned withdrawal/revocation record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WithdrawalRecord {
    pub seq: i64,
    pub version_id: String,
    pub node_id: String,
    pub reason: String,
    pub valid: ClockInterval,
    pub tx: ClockInterval,
    pub authority_key: String,
}

/// Immutable append-only stream event delivered at transaction tick `tx_time`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MemoryEvent {
    pub event_id: String,
    pub tx_time: i64,
    pub kind: EventKind,
}

/// Event variants across flat assertions, support links, withdrawals, and distractors.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum EventKind {
    AssertFact {
        assertion_id: String,
        relation: String,
        subject: String,
        value: String,
        valid_from: i64,
        valid_to: Option<i64>,
        status: EpistemicStatus,
        authority_key: String,
        evidence_ref: String,
        encoder_hash: String,
    },
    CorrectFact {
        target_assertion_id: String,
        new_version_id: String,
        relation: String,
        subject: String,
        value: String,
        valid_from: i64,
        valid_to: Option<i64>,
        status: EpistemicStatus,
        authority_key: String,
        evidence_ref: String,
        encoder_hash: String,
    },
    AddSupportGroup {
        version_id: String,
        group_id: String,
        target_id: String,
        rationale: String,
        premises: Vec<String>,
        valid_from: i64,
        valid_to: Option<i64>,
        status: EpistemicStatus,
        authority_key: String,
    },
    CorrectSupportGroup {
        target_group_id: String,
        new_version_id: String,
        target_id: String,
        rationale: String,
        premises: Vec<String>,
        valid_from: i64,
        valid_to: Option<i64>,
        status: EpistemicStatus,
        authority_key: String,
    },
    WithdrawNode {
        version_id: String,
        node_id: String,
        reason: String,
        valid_from: i64,
        valid_to: Option<i64>,
        authority_key: String,
    },
    IrrelevantNote {
        topic: String,
        body: String,
        valid_from: i64,
    },
}

/// Outcome of submitting an event through the admission boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AdmissionOutcome {
    Admitted,
    QuarantinedImagined,
    QuarantinedUnauthorized,
    IgnoredNoise,
    DuplicateIgnored,
}

impl AdmissionOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admitted => "Admitted",
            Self::QuarantinedImagined => "QuarantinedImagined",
            Self::QuarantinedUnauthorized => "QuarantinedUnauthorized",
            Self::IgnoredNoise => "IgnoredNoise",
            Self::DuplicateIgnored => "DuplicateIgnored",
        }
    }
}

/// Query mode over the two-clock store or KV journal.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum QueryKind {
    CurrentValue,
    AsOfValue,
    PreviousValue,
    IsLive,
}

/// Bitemporal point query bounded by `(as_of_v, as_of_t)` and `question_date`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MemoryQuery {
    pub kind: QueryKind,
    pub relation: String,
    pub subject: String,
    pub target_id: Option<String>,
    pub as_of_v: i64,
    pub as_of_t: i64,
    pub include_imagined: bool,
    pub question_date: Option<i64>,
}

/// Query response carrying serialized read/state size telemetry and lineage.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct QueryAnswer {
    pub value: Option<String>,
    pub is_live: bool,
    pub live_assertion_ids: Vec<String>,
    pub visible_read_bytes: usize,
    pub durable_state_bytes: usize,
    pub abstained: bool,
    pub detail: String,
}
