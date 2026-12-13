//! Typed `AsOfEvidencePacket` bridging `BitemporalKvJournal` and `TwoClockStore`
//! to `SpecFrameDescriptor` valuations (`<= 4,096 B`).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

use leonardo_verify::VerifyResult;
use leonardo_verify::bitemporal::engine::TwoClockStore;
use leonardo_verify::bitemporal::kv_journal::BitemporalKvJournal;
use leonardo_verify::bitemporal::types::{
    MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES, MemoryQuery, QueryAnswer, QueryKind,
};
use leonardo_verify::z3_adapter::SmtVal;
use serde::{Deserialize, Serialize};

pub use super::frame_collision::{FrameAmendment, FrameCollisionDecision, FrameCollisionPolicy};
use crate::cir::{DomainVarKind, DomainVarSpec, SpecFrameDescriptor};

/// Errors produced when building or validating an `AsOfEvidencePacket`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AdapterError {
    InvalidDescriptor(String),
    StoreError(String),
    PacketBudgetExceeded { bytes: usize, limit: usize },
    DurableBudgetExceeded { bytes: usize, limit: usize },
    ValueOutOfDomain { var: String, raw: String },
    FrameDigestMismatch { expected: String, actual: String },
    MissingVariables(Vec<String>),
}

impl fmt::Display for AdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDescriptor(e) => write!(f, "invalid descriptor: {e}"),
            Self::StoreError(e) => write!(f, "bitemporal store error: {e}"),
            Self::PacketBudgetExceeded { bytes, limit } => {
                write!(f, "AsOfEvidencePacket {bytes} B exceeds visible budget {limit} B")
            }
            Self::DurableBudgetExceeded { bytes, limit } => {
                write!(f, "durable state {bytes} B exceeds budget {limit} B")
            }
            Self::ValueOutOfDomain { var, raw } => {
                write!(f, "value '{raw}' for variable '{var}' violates frame domain")
            }
            Self::FrameDigestMismatch { expected, actual } => {
                write!(f, "frame digest mismatch: expected={expected}, actual={actual}")
            }
            Self::MissingVariables(vars) => {
                write!(f, "missing or withdrawn variables: {}", vars.join(", "))
            }
        }
    }
}

impl std::error::Error for AdapterError {}

/// Bounded (`<= 4,096 B`) typed as-of evidence snapshot materialized for a `SpecFrameDescriptor`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AsOfEvidencePacket {
    pub frame_digest: String,
    pub frame_epoch: u64,
    pub subject: String,
    pub as_of_v: i64,
    pub as_of_t: i64,
    pub question_date: Option<i64>,
    pub values: BTreeMap<String, SmtVal>,
    pub missing_vars: Vec<String>,
    pub live_assertion_ids: BTreeMap<String, Vec<String>>,
    pub packet_bytes: usize,
    pub durable_state_bytes: usize,
}

impl AsOfEvidencePacket {
    /// Materialize an `AsOfEvidencePacket` from a flat `BitemporalKvJournal`.
    pub fn from_kv_journal(
        desc: &SpecFrameDescriptor,
        journal: &BitemporalKvJournal,
        subject: &str,
        as_of_v: i64,
        as_of_t: i64,
        question_date: Option<i64>,
    ) -> Result<Self, AdapterError> {
        let durable = journal.durable_state_bytes();
        assemble_packet(desc, subject, as_of_v, as_of_t, question_date, durable, |q| journal.query(q))
    }

    /// Materialize an `AsOfEvidencePacket` from a support-closure `TwoClockStore`.
    pub fn from_two_clock_store(
        desc: &SpecFrameDescriptor,
        store: &TwoClockStore,
        subject: &str,
        as_of_v: i64,
        as_of_t: i64,
        question_date: Option<i64>,
    ) -> Result<Self, AdapterError> {
        let durable = store
            .durable_state_bytes()
            .map_err(|e| AdapterError::StoreError(e.to_string()))?;
        assemble_packet(desc, subject, as_of_v, as_of_t, question_date, durable, |q| store.query(q))
    }

    /// Validate completeness, frame binding, and domain bounds, yielding a concrete valuation.
    pub fn to_valuation(
        &self,
        desc: &SpecFrameDescriptor,
    ) -> Result<BTreeMap<String, SmtVal>, AdapterError> {
        desc.validate().map_err(AdapterError::InvalidDescriptor)?;
        let expected = desc.digest_hex();
        if self.frame_digest != expected {
            return Err(AdapterError::FrameDigestMismatch { expected, actual: self.frame_digest.clone() });
        }
        if !self.missing_vars.is_empty() {
            return Err(AdapterError::MissingVariables(self.missing_vars.clone()));
        }
        if !desc.eval_domain(&self.values) {
            return Err(AdapterError::InvalidDescriptor(
                "packet values failed SpecFrameDescriptor::eval_domain".into(),
            ));
        }
        Ok(self.values.clone())
    }
}

fn assemble_packet<F>(
    desc: &SpecFrameDescriptor,
    subject: &str,
    as_of_v: i64,
    as_of_t: i64,
    question_date: Option<i64>,
    durable_state_bytes: usize,
    query_fn: F,
) -> Result<AsOfEvidencePacket, AdapterError>
where
    F: Fn(&MemoryQuery) -> VerifyResult<QueryAnswer>,
{
    desc.validate().map_err(AdapterError::InvalidDescriptor)?;
    if durable_state_bytes > MAX_DURABLE_STATE_BYTES {
        return Err(AdapterError::DurableBudgetExceeded {
            bytes: durable_state_bytes,
            limit: MAX_DURABLE_STATE_BYTES,
        });
    }
    let mut values = BTreeMap::new();
    let mut missing_vars = Vec::new();
    let mut live_assertion_ids = BTreeMap::new();

    for var in &desc.variables {
        let q = MemoryQuery {
            kind: QueryKind::AsOfValue,
            relation: var.name.clone(),
            subject: subject.to_string(),
            target_id: None,
            as_of_v,
            as_of_t,
            include_imagined: false,
            question_date,
        };
        let ans = query_fn(&q).map_err(|e| AdapterError::StoreError(e.to_string()))?;
        if ans.abstained || !ans.is_live {
            missing_vars.push(var.name.clone());
            continue;
        }
        let Some(raw) = ans.value else {
            missing_vars.push(var.name.clone());
            continue;
        };
        let parsed = parse_typed_value(var, &raw)?;
        values.insert(var.name.clone(), parsed);
        live_assertion_ids.insert(var.name.clone(), ans.live_assertion_ids);
    }

    let mut packet = AsOfEvidencePacket {
        frame_digest: desc.digest_hex(),
        frame_epoch: desc.epoch,
        subject: subject.to_string(),
        as_of_v,
        as_of_t,
        question_date,
        values,
        missing_vars,
        live_assertion_ids,
        packet_bytes: 0,
        durable_state_bytes,
    };
    let bytes = serde_json::to_vec(&packet).map(|v| v.len()).unwrap_or(usize::MAX);
    packet.packet_bytes = bytes;
    let final_bytes = serde_json::to_vec(&packet).map(|v| v.len()).unwrap_or(usize::MAX);
    packet.packet_bytes = final_bytes;
    if final_bytes > MAX_VISIBLE_READ_BYTES {
        return Err(AdapterError::PacketBudgetExceeded {
            bytes: final_bytes,
            limit: MAX_VISIBLE_READ_BYTES,
        });
    }
    Ok(packet)
}

fn parse_typed_value(var: &DomainVarSpec, raw: &str) -> Result<SmtVal, AdapterError> {
    let trimmed = raw.trim();
    match var.kind {
        DomainVarKind::Bool => match trimmed.to_ascii_lowercase().as_str() {
            "true" | "1" => Ok(SmtVal::Bool(true)),
            "false" | "0" => Ok(SmtVal::Bool(false)),
            _ => Err(AdapterError::ValueOutOfDomain { var: var.name.clone(), raw: raw.to_string() }),
        },
        DomainVarKind::BoundedInt { min, max } => {
            let n = trimmed
                .parse::<i64>()
                .map_err(|_| AdapterError::ValueOutOfDomain { var: var.name.clone(), raw: raw.to_string() })?;
            if n < min || n > max {
                return Err(AdapterError::ValueOutOfDomain { var: var.name.clone(), raw: raw.to_string() });
            }
            Ok(SmtVal::Int(n))
        }
    }
}
