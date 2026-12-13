//! Suspend- and reboot-aware clock stamps (`CLOCK_BOOTTIME` + boot identity).
//!
//! A [`ClockStamp`] binds a kernel boot identity digest (`boot_id_hash`),
//! monotonic `CLOCK_BOOTTIME` nanoseconds, and wall-clock epoch seconds so
//! deadlines and cooldowns remain sound across both lid-closed suspend and
//! host reboots without relying on I/O or global clocks.

use crate::resource::Digest;

/// A pure snapshot of boot identity, `CLOCK_BOOTTIME` nanoseconds, and wall-clock epoch seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockStamp {
    /// SHA-256 digest of the host's current boot identifier (e.g. `/proc/sys/kernel/random/boot_id`).
    pub boot_id_hash: Digest,
    /// Nanoseconds elapsed since boot, including time spent suspended (`CLOCK_BOOTTIME`).
    pub boottime_ns: u64,
    /// Wall-clock Unix epoch seconds observed alongside `boottime_ns`.
    pub wall_epoch_secs: u64,
}

impl ClockStamp {
    /// Returns `true` if `self` was sampled on a different boot than `earlier`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn is_rebooted_since(&self, earlier: ClockStamp) -> bool {
        self.boot_id_hash != earlier.boot_id_hash
    }

    /// Returns nanoseconds elapsed from `earlier` to `self` on the same boot,
    /// or `None` if a reboot occurred or `self.boottime_ns < earlier.boottime_ns`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn elapsed_boottime_ns(&self, earlier: ClockStamp) -> Option<u64> {
        if self.is_rebooted_since(earlier) {
            return None;
        }
        self.boottime_ns.checked_sub(earlier.boottime_ns)
    }

    /// Returns `true` when the deadline `self` has expired at `now`:
    /// either the boot identity changed, `now.boottime_ns >= self.boottime_ns`,
    /// or `now.wall_epoch_secs >= self.wall_epoch_secs`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn is_expired_at(&self, now: ClockStamp) -> bool {
        now.boot_id_hash != self.boot_id_hash
            || now.boottime_ns >= self.boottime_ns
            || now.wall_epoch_secs >= self.wall_epoch_secs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(boot: u8, boottime_ns: u64, wall_epoch_secs: u64) -> ClockStamp {
        ClockStamp {
            boot_id_hash: Digest::from_bytes([boot; 32]),
            boottime_ns,
            wall_epoch_secs,
        }
    }

    #[test]
    fn normal_progression_on_same_boot() {
        let t0 = stamp(1, 10_000_000_000, 1_700_000_000);
        let deadline = stamp(1, 20_000_000_000, 1_700_000_010);
        let t1 = stamp(1, 15_000_000_000, 1_700_000_005);
        let t2 = stamp(1, 20_000_000_000, 1_700_000_010);

        assert!(!t1.is_rebooted_since(t0));
        assert_eq!(t1.elapsed_boottime_ns(t0), Some(5_000_000_000));
        assert_eq!(t0.elapsed_boottime_ns(t1), None);
        assert!(!deadline.is_expired_at(t1));
        assert!(deadline.is_expired_at(t2));
    }

    #[test]
    fn lid_closed_suspend_advances_boottime_with_same_boot_id() {
        let before_suspend = stamp(7, 100_000_000_000, 1_700_000_100);
        let deadline = stamp(7, 130_000_000_000, 1_700_000_130);
        // Host suspended for 45 seconds: boot_id_hash unchanged, boottime_ns and wall advance.
        let after_resume = stamp(7, 145_000_000_000, 1_700_000_145);

        assert!(!after_resume.is_rebooted_since(before_suspend));
        assert_eq!(
            after_resume.elapsed_boottime_ns(before_suspend),
            Some(45_000_000_000)
        );
        assert!(deadline.is_expired_at(after_resume));
    }

    #[test]
    fn reboot_invalidates_elapsed_boottime_and_expires_deadline() {
        let boot1 = stamp(1, 500_000_000_000, 1_700_000_500);
        let deadline = stamp(1, 600_000_000_000, 1_700_000_600);
        // Host rebooted quickly: boottime_ns and wall_epoch_secs are smaller, boot_id_hash changed.
        let boot2 = stamp(2, 5_000_000_000, 1_700_000_510);

        assert!(boot2.is_rebooted_since(boot1));
        assert_eq!(boot2.elapsed_boottime_ns(boot1), None);
        assert!(deadline.is_expired_at(boot2));
    }

    #[test]
    fn wall_epoch_alone_expires_deadline_even_if_boottime_behind() {
        let deadline = stamp(3, 200_000_000_000, 1_700_000_200);
        let now = stamp(3, 150_000_000_000, 1_700_000_200);
        assert!(deadline.is_expired_at(now));
    }
}
