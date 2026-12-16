#![no_std]
//! # nomos-substrate
//!
//! **Driven port.** Evidence and effects at the operating-system boundary:
//! `observe` returns Observations and `apply` returns effect receipts.
//! Assessment, planning, and verification are core semantics (ADR 0006), so
//! no adapter decides what satisfaction means.
//!
//! The port is two capabilities (ADR 0013 §1, ADR 0006 note). [`Observe`]
//! reads; [`Mutate`] changes. Trace is handed an `Observe` and nothing else,
//! so a mutation from Trace does not compile (N1). Both are synchronous and
//! typed: a transport failure while observing is a failed collection, which
//! core assesses as Indeterminate, and a lost receipt is a deadline that
//! passes in the kernel.
//!
//! Adapters: `nomos-substrate-linux`, `nomos-substrate-mock`.

extern crate alloc;

use alloc::vec::Vec;

use nomos_core::effect::{Apply, Receipt};
use nomos_core::observation::Observation;
use nomos_core::resource::{Digest, ResourceKey};
use nomos_core::time::ClockStamp;

pub mod nix;

/// The observe capability: evidence about resources, never a verdict.
pub trait Observe {
    /// One Observation or more per resource in `resources`, each of the
    /// resource's family. A resource that cannot be read yields an
    /// Observation whose collection failed, never an absent resource; a
    /// family the adapter does not serve yields one whose collection failed
    /// as `Unsupported`.
    fn observe(&mut self, resources: &[ResourceKey]) -> Vec<Observation>;
}

/// The mutate capability: performs one execution and reports on it.
pub trait Mutate {
    /// Performs `request` and returns what is known of it, in order. An
    /// adapter performs an execution at most once per idempotency key: a
    /// request whose key it has seen returns the receipts it returned then,
    /// and changes nothing (fencing-and-idempotency.md). The effect can
    /// cause no change after `request.settle_by`.
    fn apply(&mut self, request: &Apply) -> Vec<Receipt>;

    /// Returns the adapter's current clock instant when observable (`None` relies on kernel clock).
    fn current_instant(&self) -> Option<nomos_core::observation::Instant> {
        None
    }

    /// Returns the adapter's current clock stamp (`boot_id_hash`, `boottime_ns`,
    /// and `wall_epoch_secs`).
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    fn clock_stamp(&self) -> ClockStamp {
        ClockStamp {
            boot_id_hash: Digest::from_bytes([0; 32]),
            boottime_ns: self.current_instant().map_or(0, |instant| instant.0),
            wall_epoch_secs: 0,
        }
    }
}

/// Where an adapter gets the bytes an exact file requirement names by
/// digest ([ADR 0017](../../../../docs/adr/0017-local-store.md)). The
/// composition root backs it with the Cell's content store. An adapter
/// checks the digest of what it is given and treats a mismatch as absence.
pub trait ContentSource {
    /// The bytes whose SHA-256 digest is `digest`, if the source has them.
    fn bytes(&self, digest: &Digest) -> Option<Vec<u8>>;
}
