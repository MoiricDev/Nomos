#![no_std]
//! # nomos-store
//!
//! **Driven port.** Persistence contracts: append-only Event Log,
//! materialized state, Action idempotency keys, Plans and Canons.
//!
//! Implemented, milestone `05-transition-kernel`: [`EventLog`], the
//! append-only log the transition kernel's snapshot is a fold of. Its Event
//! type is the application's, so the port is generic over it.
//!
//! Milestone `09-file-and-directory`: [`ContentStore`], the Cell's
//! digest-addressed store of the bytes file Conditions name
//! ([ADR 0017](../../../../docs/adr/0017-local-store.md)).
//!
//! Adapters: `nomos-store-fs`, the Cell's local disk. Loom's storage engine
//! is pending the persistence ablation (redb vs SQLite vs LMDB-family). The
//! transition kernel's tests use an in-memory log with injectable faults.

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use nomos_core::lease::Lease;
use nomos_core::offload::budget::BudgetSnapshot;
use nomos_core::offload::fsm::{Event, OffloadState};
use nomos_core::resource::Digest;
use nomos_core::time::ClockStamp;

/// The log refused an append; nothing of the batch was stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

impl fmt::Display for Full {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the Event Log cannot accept an append")
    }
}

impl core::error::Error for Full {}

/// An append-only sequence of Events (N7). There is no update and no
/// delete: an Event appended stays at its position.
pub trait EventLog<E> {
    /// Appends `batch` atomically: every Event of it, or none (ADR 0012 §1).
    ///
    /// Complexity: adapter-defined; at least $O(\lvert \text{batch} \rvert)$ time
    /// and $O(1)$–$O(\lvert \text{batch} \rvert)$ auxiliary space.
    fn append(&mut self, batch: &[E]) -> Result<(), Full>;

    /// Every Event, in append order, as a borrowed slice.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary heap space.
    fn events_slice(&self) -> &[E];

    /// Every Event, in append order.
    ///
    /// Complexity: $O(\lvert E \rvert)$ time and auxiliary heap space.
    /// Prefer [`EventLog::events_slice`] to avoid allocation.
    fn events(&self) -> Vec<E>
    where
        E: Clone,
    {
        self.events_slice().to_vec()
    }
}

/// Why the content store could not do what was asked. Nothing was stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentError {
    /// The bytes on disk do not have the digest they are stored under.
    Corrupt,
    /// The operating system refused, with this error text.
    Io(String),
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContentError::Corrupt => f.write_str("stored content does not match its digest"),
            ContentError::Io(e) => write!(f, "content store: {e}"),
        }
    }
}

impl core::error::Error for ContentError {}

/// A store of immutable blobs addressed by their SHA-256 digest (ADR 0017
/// §2). An entry never changes once stored.
pub trait ContentStore {
    /// Stores `bytes` and returns their digest. Storing bytes already
    /// present changes nothing.
    fn put(&mut self, bytes: &[u8]) -> Result<Digest, ContentError>;

    /// The bytes stored under `digest`: `Ok(None)` when there are none, and
    /// `Err(Corrupt)` when what is stored does not have that digest.
    fn get(&self, digest: &Digest) -> Result<Option<Vec<u8>>, ContentError>;
}

/// A value an Event Log can hold on disk: bytes out and bytes in (ADR 0017
/// §3). The application implements it for what it journals; an adapter
/// stores the bytes without interpreting them.
pub trait Record: Sized {
    /// The value's bytes.
    fn encode(&self) -> Vec<u8>;

    /// The value `bytes` encode, or `None` when they encode none.
    fn decode(bytes: &[u8]) -> Option<Self>;
}

/// Error returned by [`LeaseStore`] and [`OffloadLedger`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// A lease or state transition conflicted with an existing active record.
    Conflict(String),
    /// The requested record was not found.
    NotFound(String),
    /// Stored data failed domain decoding or integrity checks.
    InvalidData(String),
    /// Backend storage or I/O failure.
    Backend(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict(msg) => write!(f, "store conflict: {msg}"),
            Self::NotFound(msg) => write!(f, "store not found: {msg}"),
            Self::InvalidData(msg) => write!(f, "store invalid data: {msg}"),
            Self::Backend(msg) => write!(f, "store backend error: {msg}"),
        }
    }
}

impl core::error::Error for StoreError {}

/// Atomic offload state transition persisted before any external cloud RPC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffloadTransition {
    /// Unique offload job identifier.
    pub job_id: String,
    /// Billing month key (for example `"2026-12"`).
    pub month: String,
    /// Billing day key (for example `"2026-12-12"`).
    pub day: String,
    /// Target FSM state after transition.
    pub next_state: OffloadState,
    /// Lifecycle event that triggered the transition.
    pub event: Event,
    /// Optional suspend-safe lease to upsert (`Some`) or leave unchanged (`None`).
    pub lease: Option<Lease>,
    /// Committed spend in micro-USD for this job.
    pub spent_micro_usd: u64,
    /// Reserved worst-case spend in micro-USD for this job.
    pub reserved_micro_usd: u64,
    /// Clock stamp recorded with this transition.
    pub recorded_at: ClockStamp,
}

/// Driven port for suspend- and reboot-safe workload/offload leases.
pub trait LeaseStore {
    /// Acquires `lease` if no non-stale lease with the same ID is active at `now`.
    fn acquire(&mut self, lease: &Lease, now: ClockStamp) -> Result<(), StoreError>;

    /// Releases the lease identified by `id`, returning `true` if a row was removed.
    fn release(&mut self, id: &str) -> Result<bool, StoreError>;

    /// Counts active, non-stale leases at `now` without materializing lease rows.
    fn count_active(&self, now: ClockStamp) -> Result<usize, StoreError>;

    /// Lists all active, non-stale leases at `now`.
    fn list_active(&self, now: ClockStamp) -> Result<Vec<Lease>, StoreError>;
}

/// Driven port for durable offload budget and FSM transition persistence.
pub trait OffloadLedger {
    /// Applies idempotent schema migrations.
    fn migrate(&mut self) -> Result<(), StoreError>;

    /// Reads the current micro-USD [`BudgetSnapshot`] for `month` and `day`.
    fn read_budget_snapshot(&self, month: &str, day: &str) -> Result<BudgetSnapshot, StoreError>;

    /// Persists `transition` atomically before any external RPC is dispatched.
    fn commit_transition_atomically(
        &mut self,
        transition: &OffloadTransition,
    ) -> Result<(), StoreError>;
}
