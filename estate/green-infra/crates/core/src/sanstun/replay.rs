const WORDS: usize = 32;
/// Total replay sliding window span in packets (`2048` bits).
pub const REPLAY_WINDOW_BITS: u64 = (WORDS * 64) as u64;

/// Deterministic RFC 6479-style 2048-bit anti-replay sliding window.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReplayWindow {
    last_counter: u64,
    bitmap: [u64; WORDS],
    initialized: bool,
}

impl ReplayWindow {
    pub const fn new() -> Self {
        Self {
            last_counter: 0,
            bitmap: [0u64; WORDS],
            initialized: false,
        }
    }

    pub const fn last_counter(&self) -> u64 {
        self.last_counter
    }

    /// Returns `true` and records `counter` if unseen and inside window; `false` if duplicate/stale.
    pub fn check_and_accept(&mut self, counter: u64) -> bool {
        if !self.initialized {
            self.initialized = true;
            self.last_counter = counter;
            self.bitmap[0] = 1;
            return true;
        }

        if counter > self.last_counter {
            let shift = counter - self.last_counter;
            if shift >= REPLAY_WINDOW_BITS {
                self.bitmap = [0u64; WORDS];
            } else {
                self.shift_left(shift as usize);
            }
            self.last_counter = counter;
            self.bitmap[0] |= 1;
            return true;
        }

        let delta = self.last_counter - counter;
        if delta >= REPLAY_WINDOW_BITS {
            return false;
        }

        let word = (delta / 64) as usize;
        let bit = (delta % 64) as u32;
        let mask = 1u64 << bit;
        if (self.bitmap[word] & mask) != 0 {
            return false;
        }
        self.bitmap[word] |= mask;
        true
    }

    fn shift_left(&mut self, shift: usize) {
        let word_shift = shift / 64;
        let bit_shift = shift % 64;

        for i in (0..WORDS).rev() {
            let mut val = 0u64;
            if i >= word_shift {
                val = self.bitmap[i - word_shift] << bit_shift;
                if bit_shift > 0 && i > word_shift {
                    val |= self.bitmap[i - word_shift - 1] >> (64 - bit_shift);
                }
            }
            self.bitmap[i] = val;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_window_rejects_duplicates_and_stale_out_of_window_nonces() {
        let mut rw = ReplayWindow::new();
        assert!(rw.check_and_accept(10));
        assert!(!rw.check_and_accept(10));
        assert!(rw.check_and_accept(5));
        assert!(!rw.check_and_accept(5));
        assert!(rw.check_and_accept(3000));
        assert!(!rw.check_and_accept(10));
        assert!(rw.check_and_accept(2999));
        assert!(!rw.check_and_accept(2999));
    }
}
