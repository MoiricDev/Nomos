//! Suspend- and reboot-aware workload and offload leases.
//!
//! A [`Lease`] binds an ownership generation, a micro-USD budget reservation,
//! and a [`ClockStamp`] expiration deadline so staleness detection remains
//! sound across lid-closed suspend and host reboots without I/O or global clocks.

use alloc::string::String;

use crate::time::ClockStamp;

/// A suspend- and reboot-safe lease with a micro-USD reservation fence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lease {
    /// Unique lease identifier.
    pub id: String,
    /// Logical owner holding the lease (for example, a job or worker ID).
    pub owner: String,
    /// Monotonic fencing generation for this lease.
    pub generation: u64,
    /// Suspend- and reboot-aware expiration stamp.
    pub expires: ClockStamp,
    /// Micro-USD budget reserved under this lease.
    pub reserved_micro_usd: u64,
}

impl Lease {
    /// Returns `true` when this lease is stale at `now`:
    /// either `boot_id_hash` changed across a reboot, `now.boottime_ns` reached
    /// `expires.boottime_ns`, or `now.wall_epoch_secs` reached `expires.wall_epoch_secs`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn is_stale(&self, now: ClockStamp) -> bool {
        self.expires.is_expired_at(now)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;
    use crate::resource::Digest;

    fn stamp(boot: u8, boottime_ns: u64, wall_epoch_secs: u64) -> ClockStamp {
        ClockStamp {
            boot_id_hash: Digest::from_bytes([boot; 32]),
            boottime_ns,
            wall_epoch_secs,
        }
    }

    fn sample_lease(expires: ClockStamp) -> Lease {
        Lease {
            id: "lease-1".to_string(),
            owner: "worker-a".to_string(),
            generation: 1,
            expires,
            reserved_micro_usd: 250_000,
        }
    }

    #[test]
    fn active_lease_is_not_stale_before_deadline_on_same_boot() {
        let lease = sample_lease(stamp(1, 200_000_000_000, 1_700_000_200));
        let now = stamp(1, 150_000_000_000, 1_700_000_150);
        assert!(!lease.is_stale(now));
    }

    #[test]
    fn boot_id_change_marks_lease_stale_even_with_earlier_clocks() {
        let lease = sample_lease(stamp(1, 500_000_000_000, 1_700_000_500));
        let after_reboot = stamp(2, 10_000_000_000, 1_700_000_100);
        assert!(lease.is_stale(after_reboot));
    }

    #[test]
    fn boottime_expiry_marks_lease_stale_across_suspend() {
        let lease = sample_lease(stamp(4, 130_000_000_000, 1_700_000_999));
        let after_suspend = stamp(4, 130_000_000_000, 1_700_000_120);
        assert!(lease.is_stale(after_suspend));
    }

    #[test]
    fn wall_epoch_expiry_marks_lease_stale() {
        let lease = sample_lease(stamp(4, 900_000_000_000, 1_700_000_200));
        let now = stamp(4, 100_000_000_000, 1_700_000_200);
        assert!(lease.is_stale(now));
    }
}
