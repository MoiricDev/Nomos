//! K5 pure deterministic exponential backoff with [`Digest`]-seeded jitter.
//!
//! No clocks, randomness, or I/O: all delays are computed in integer
//! milliseconds from `(policy, attempt, seed)`.

use crate::resource::Digest;

/// Bounded exponential backoff policy with deterministic jitter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Initial delay in milliseconds before the first retry (`attempt = 0`).
    pub base_delay_ms: u64,
    /// Maximum delay in milliseconds after exponential growth and jitter.
    pub max_delay_ms: u64,
    /// Maximum number of retries permitted (`attempt < max_attempts`).
    pub max_attempts: u32,
    /// Maximum additive jitter percentage (`0..=100`).
    pub jitter_pct: u8,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            base_delay_ms: 250,
            max_delay_ms: 16_000,
            max_attempts: 5,
            jitter_pct: 25,
        }
    }
}

impl RetryPolicy {
    /// Creates a new [`RetryPolicy`], clamping `jitter_pct` to `100`.
    ///
    /// Time: $O(1)$. Auxiliary space: $O(1)$.
    pub const fn new(
        base_delay_ms: u64,
        max_delay_ms: u64,
        max_attempts: u32,
        jitter_pct: u8,
    ) -> Self {
        let clamped_jitter = if jitter_pct > 100 { 100 } else { jitter_pct };
        Self {
            base_delay_ms,
            max_delay_ms,
            max_attempts,
            jitter_pct: clamped_jitter,
        }
    }

    /// Returns `true` when `attempt` is within `max_attempts`.
    ///
    /// Time: $O(1)$. Auxiliary space: $O(1)$.
    pub const fn can_retry(&self, attempt: u32) -> bool {
        attempt < self.max_attempts
    }

    /// Computes deterministic backoff delay in milliseconds for `attempt` (`0..max_attempts`).
    ///
    /// Returns `None` once `attempt >= self.max_attempts`.
    ///
    /// Time: $O(1)$. Auxiliary space: $O(1)$.
    pub fn delay_ms(&self, attempt: u32, seed: Digest) -> Option<u64> {
        if !self.can_retry(attempt) {
            return None;
        }
        let shift = attempt.min(63);
        let exp = self.base_delay_ms.saturating_mul(1u64 << shift);
        let cap_pct = u64::from(self.jitter_pct.min(100));
        let extra = if cap_pct == 0 {
            0
        } else {
            let byte = seed.as_bytes()[(attempt as usize) % 32];
            let mixed = u64::from(byte).wrapping_add(u64::from(attempt));
            let pct = mixed % (cap_pct + 1);
            exp.saturating_mul(pct) / 100
        };
        Some(exp.saturating_add(extra).min(self.max_delay_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::RetryPolicy;
    use crate::resource::Digest;

    #[test]
    fn exponential_growth_caps_at_max_and_stops_at_max_attempts() {
        let policy = RetryPolicy::new(100, 500, 4, 0);
        let seed = Digest::from_bytes([0u8; 32]);

        assert_eq!(policy.delay_ms(0, seed), Some(100));
        assert_eq!(policy.delay_ms(1, seed), Some(200));
        assert_eq!(policy.delay_ms(2, seed), Some(400));
        assert_eq!(policy.delay_ms(3, seed), Some(500));
        assert_eq!(policy.delay_ms(4, seed), None);
    }

    #[test]
    fn jitter_is_deterministic_and_bounded_by_max_delay() {
        let policy = RetryPolicy::new(250, 16_000, 5, 25);
        let seed_a = Digest::from_bytes([0x5a; 32]);
        let seed_b = Digest::from_bytes([0xa5; 32]);

        let d0_a = policy.delay_ms(0, seed_a).unwrap();
        assert_eq!(policy.delay_ms(0, seed_a), Some(d0_a));
        assert!((250..=312).contains(&d0_a));

        let d0_b = policy.delay_ms(0, seed_b).unwrap();
        assert_ne!(d0_a, d0_b);

        for attempt in 0..5 {
            let d = policy.delay_ms(attempt, seed_a).unwrap();
            assert!(d <= policy.max_delay_ms);
        }
    }

    #[test]
    fn overflow_attempts_saturate_without_panic() {
        let policy = RetryPolicy::new(u64::MAX / 2, 10_000, u32::MAX, 100);
        let seed = Digest::from_bytes([0xff; 32]);
        assert_eq!(policy.delay_ms(100, seed), Some(10_000));
    }
}
