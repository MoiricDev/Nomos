use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use petgraph::stable_graph::NodeIndex;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum mutation attempts before a node transitions to `Poisoned`.
pub const MAX_RETRIES: u32 = 5;
/// Maximum `InspectByIdempotencyKey` retries for transient inspection errors.
pub const MAX_INSPECT_RETRIES: u32 = 8;

/// Monotonic virtual/boot-relative timestamp in milliseconds.
///
/// Never persists wall-clock time; WAL records store `remaining_ms` relative
/// to this clock and restore deadlines against a fresh `boot_epoch` on restart.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct MonoTime(pub u64);

impl MonoTime {
    pub fn add_ms(self, delta_ms: u64) -> Self {
        Self(self.0.saturating_add(delta_ms))
    }

    pub fn saturating_sub(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

/// Monotonic fencing token preventing stale async completions from mutating state.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Generation(pub u64);

/// Envelope handling routing and generation fencing before touching domain state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routed<T> {
    pub node: NodeIndex,
    pub generation: Generation,
    pub payload: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    Create,
    Update,
    Delete,
    Inspect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvergedSnapshot {
    pub actual_checksum: [u8; 32],
    pub effective_spec_hash: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceState {
    Converged {
        checksum: [u8; 32],
        effective_hash: [u8; 32],
    },
    Blocked,
    Runnable {
        op: Operation,
        next_attempt: u32,
    },
    InFlight {
        op: Operation,
        attempt: u32,
        idempotency_key: [u8; 32],
    },
    Backoff {
        op: Operation,
        next_attempt: u32,
        until: MonoTime,
    },
    Suspect {
        op: Operation,
        attempt: u32,
        idempotency_key: [u8; 32],
        inspect_attempt: u32,
    },
    SuspectInspecting {
        op: Operation,
        attempt: u32,
        idempotency_key: [u8; 32],
        inspect_attempt: u32,
    },
    SuspectBackoff {
        op: Operation,
        attempt: u32,
        idempotency_key: [u8; 32],
        inspect_attempt: u32,
        until: MonoTime,
    },
    Poisoned {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceNode {
    pub urn: String,
    pub generation: Generation,
    pub state: ResourceState,
    pub base_spec_hash: [u8; 32],
    pub effective_spec_hash: [u8; 32],
    pub last_converged: Option<ConvergedSnapshot>,
}

impl ResourceNode {
    pub fn new(urn: impl Into<String>, base_spec_hash: [u8; 32]) -> Self {
        Self {
            urn: urn.into(),
            generation: Generation(0),
            state: ResourceState::Blocked,
            base_spec_hash,
            effective_spec_hash: base_spec_hash,
            last_converged: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    HardDependency,
    OutputBinding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainCommand {
    ExecuteOp {
        urn: String,
        op: Operation,
        effective_spec_hash: [u8; 32],
        idempotency_key: [u8; 32],
    },
    InspectByIdempotencyKey {
        urn: String,
        idempotency_key: [u8; 32],
    },
    CancelInFlight,
}

impl DomainCommand {
    pub fn is_mutating(&self) -> bool {
        matches!(
            self,
            DomainCommand::ExecuteOp {
                op: Operation::Create | Operation::Update | Operation::Delete,
                ..
            }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainEvent {
    OpSucceeded { actual_checksum: [u8; 32] },
    OpFailed { error: String, retryable: bool },
    OpTimedOut,
    InspectConfirmedExists { actual_checksum: [u8; 32] },
    InspectConfirmedNotFound,
    InspectTransientError { error: String },
    DriftDetected { actual_checksum: [u8; 32] },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WalOutcome {
    Converged {
        actual_checksum: [u8; 32],
        effective_spec_hash: [u8; 32],
    },
    Backoff {
        op: Operation,
        next_attempt: u32,
        remaining_ms: u64,
    },
    Suspect {
        op: Operation,
        attempt: u32,
        idempotency_key: [u8; 32],
    },
    Poisoned {
        reason: String,
    },
}

/// Journal entry emitted by the Core for the Runtime's Group-Commit WAL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WalRecord {
    Intent {
        boot_epoch: u64,
        urn: String,
        generation: u64,
        op: Operation,
        effective_spec_hash: [u8; 32],
        idempotency_key: [u8; 32],
        attempt: u32,
    },
    Outcome {
        boot_epoch: u64,
        urn: String,
        generation: u64,
        outcome: WalOutcome,
    },
}

impl WalRecord {
    pub fn urn(&self) -> &str {
        match self {
            Self::Intent { urn, .. } | Self::Outcome { urn, .. } => urn.as_str(),
        }
    }

    pub fn sort_key(&self) -> (u64, u64, u8) {
        match self {
            Self::Intent {
                boot_epoch,
                generation,
                ..
            } => (*boot_epoch, *generation, 0),
            Self::Outcome {
                boot_epoch,
                generation,
                ..
            } => (*boot_epoch, *generation, 1),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepOutput {
    pub wal_deltas: Vec<WalRecord>,
    pub commands: Vec<Routed<DomainCommand>>,
    pub next_wakeup: Option<MonoTime>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReconcileSummary {
    pub total: usize,
    pub converged: usize,
    pub blocked: usize,
    pub runnable: usize,
    pub in_flight: usize,
    pub backoff: usize,
    pub suspect: usize,
    pub poisoned: usize,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum EngineError {
    #[error("dependency graph contains a cycle")]
    CyclicGraph,

    #[error("duplicate resource URN in graph: {0}")]
    DuplicateUrn(String),

    #[error("max_concurrency must be at least 1")]
    ZeroConcurrency,
}

pub(crate) fn latest_wal_per_urn(records: &[WalRecord]) -> BTreeMap<&str, &WalRecord> {
    let mut map: BTreeMap<&str, &WalRecord> = BTreeMap::new();
    for rec in records {
        let urn = rec.urn();
        match map.get(urn) {
            Some(prev) if prev.sort_key() >= rec.sort_key() => {}
            _ => {
                map.insert(urn, rec);
            }
        }
    }
    map
}
