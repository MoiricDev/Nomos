use crate::aspects::TimerTag;
use boundary::SliceWriter;

const BUCKETS: usize = 64;
const MAX_TIMERS: usize = 256;
const OCCUPIED_WORDS: usize = MAX_TIMERS / 64;
const NONE: u16 = u16::MAX;

/// Level 0 tick = 1 ms (in ns).
pub const L0_TICK_NS: u64 = 1_000_000;
/// Level 1 tick = 64 ms (in ns).
pub const L1_TICK_NS: u64 = 64 * L0_TICK_NS;
/// Level 2 tick = 4,096 ms (in ns).
pub const L2_TICK_NS: u64 = 64 * L1_TICK_NS;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TimerHandle(u32);

impl TimerHandle {
    const fn new(slot: u16, gen_num: u16) -> Self {
        Self(((gen_num as u32) << 16) | (slot as u32))
    }

    const fn slot(self) -> usize {
        (self.0 & 0xFFFF) as usize
    }

    const fn gen_num(self) -> u16 {
        (self.0 >> 16) as u16
    }
}

#[derive(Copy, Clone, Debug)]
struct TimerSlot {
    active: bool,
    gen_num: u16,
    deadline_ns: u64,
    tag: TimerTag,
    next: u16,
}

impl Default for TimerSlot {
    fn default() -> Self {
        Self {
            active: false,
            gen_num: 0,
            deadline_ns: 0,
            tag: TimerTag::QuicIdle { conn_slot: 0 },
            next: NONE,
        }
    }
}

/// Zero-allocation 3-level hierarchical timer wheel (1ms / 64ms / 4s buckets)
/// with `u64` occupied bitmasks (`O(1)` next-wakeup) and overflow-safe draining.
pub struct TimerWheel {
    cursor_ms: u64,
    l0: [u16; BUCKETS],
    l1: [u16; BUCKETS],
    l2: [u16; BUCKETS],
    slots: [TimerSlot; MAX_TIMERS],
    occupied: [u64; OCCUPIED_WORDS],
    min_deadline_ns: Option<u64>,
    free_head: u16,
    active_count: usize,
}

impl TimerWheel {
    pub fn new(start_ns: u64) -> Self {
        let mut slots = [TimerSlot::default(); MAX_TIMERS];
        for (i, slot) in slots.iter_mut().enumerate() {
            slot.next = if i + 1 < MAX_TIMERS {
                (i + 1) as u16
            } else {
                NONE
            };
        }
        Self {
            cursor_ms: start_ns / L0_TICK_NS,
            l0: [NONE; BUCKETS],
            l1: [NONE; BUCKETS],
            l2: [NONE; BUCKETS],
            slots,
            occupied: [0u64; OCCUPIED_WORDS],
            min_deadline_ns: None,
            free_head: 0,
            active_count: 0,
        }
    }

    pub fn schedule(&mut self, deadline_ns: u64, tag: TimerTag) -> Option<TimerHandle> {
        let idx = self.free_head;
        if idx == NONE {
            return None;
        }
        let slot_idx = idx as usize;
        self.free_head = self.slots[slot_idx].next;

        let next_gen = self.slots[slot_idx].gen_num.wrapping_add(1);
        self.slots[slot_idx] = TimerSlot {
            active: true,
            gen_num: next_gen,
            deadline_ns,
            tag,
            next: NONE,
        };
        self.set_occupied(slot_idx);
        self.active_count += 1;
        self.min_deadline_ns = Some(
            self.min_deadline_ns
                .map_or(deadline_ns, |prev| prev.min(deadline_ns)),
        );
        self.insert_into_bucket(idx, deadline_ns);
        Some(TimerHandle::new(idx, next_gen))
    }

    pub fn cancel(&mut self, handle: TimerHandle) -> bool {
        let idx = handle.slot();
        if idx >= MAX_TIMERS {
            return false;
        }
        let slot = &mut self.slots[idx];
        if !slot.active || slot.gen_num != handle.gen_num() {
            return false;
        }
        let removed_deadline = slot.deadline_ns;
        slot.active = false;
        self.clear_occupied(idx);
        self.active_count = self.active_count.saturating_sub(1);
        if self.min_deadline_ns == Some(removed_deadline) {
            self.recompute_min_deadline();
        }
        true
    }

    /// Advances the wheel to `now_ns`, writing fired [`TimerTag`]s into `out` without allocating.
    /// If `out` fills before all expired timers drain, remaining expired timers stay armed.
    pub fn advance(&mut self, now_ns: u64, out: &mut SliceWriter<'_, TimerTag>) -> usize {
        let target_ms = now_ns / L0_TICK_NS;
        let start_written = out.written();

        if self.active_count == 0 {
            if target_ms > self.cursor_ms {
                self.cursor_ms = target_ms;
            }
            return 0;
        }

        while self.cursor_ms <= target_ms {
            let l0_idx = (self.cursor_ms as usize) & (BUCKETS - 1);
            self.drain_l0_bucket(l0_idx, now_ns, out);

            if out.is_full() || self.cursor_ms == target_ms {
                break;
            }

            self.cursor_ms += 1;
            if (self.cursor_ms & (BUCKETS as u64 - 1)) == 0 {
                let l1_idx = ((self.cursor_ms >> 6) as usize) & (BUCKETS - 1);
                self.cascade_l1(l1_idx);
                if (self.cursor_ms & ((BUCKETS as u64 * BUCKETS as u64) - 1)) == 0 {
                    let l2_idx = ((self.cursor_ms >> 12) as usize) & (BUCKETS - 1);
                    self.cascade_l2(l2_idx);
                }
            }

            if self.active_count == 0 {
                self.cursor_ms = target_ms;
                break;
            }
        }

        out.written() - start_written
    }

    /// Returns the earliest armed timer deadline in `O(1)` time without linear slot scanning.
    #[inline]
    pub const fn next_wakeup_ns(&self) -> Option<u64> {
        self.min_deadline_ns
    }

    #[inline]
    fn set_occupied(&mut self, slot_idx: usize) {
        self.occupied[slot_idx >> 6] |= 1u64 << (slot_idx & 63);
    }

    #[inline]
    fn clear_occupied(&mut self, slot_idx: usize) {
        self.occupied[slot_idx >> 6] &= !(1u64 << (slot_idx & 63));
    }

    fn recompute_min_deadline(&mut self) {
        if self.active_count == 0 {
            self.min_deadline_ns = None;
            return;
        }
        let mut earliest: Option<u64> = None;
        for (word_idx, &word) in self.occupied.iter().enumerate() {
            let mut bits = word;
            while bits != 0 {
                let tz = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let slot = &self.slots[(word_idx << 6) | tz];
                if slot.active {
                    earliest = Some(earliest.map_or(slot.deadline_ns, |p| p.min(slot.deadline_ns)));
                }
            }
        }
        self.min_deadline_ns = earliest;
    }

    fn insert_into_bucket(&mut self, slot_idx: u16, deadline_ns: u64) {
        let due_ms = deadline_ns / L0_TICK_NS;
        let delta_ms = due_ms.saturating_sub(self.cursor_ms);

        if delta_ms < BUCKETS as u64 {
            let b = (due_ms.max(self.cursor_ms) as usize) & (BUCKETS - 1);
            self.slots[slot_idx as usize].next = self.l0[b];
            self.l0[b] = slot_idx;
        } else if delta_ms < (BUCKETS * BUCKETS) as u64 {
            let b = ((due_ms >> 6) as usize) & (BUCKETS - 1);
            self.slots[slot_idx as usize].next = self.l1[b];
            self.l1[b] = slot_idx;
        } else {
            let clamped_ms = self
                .cursor_ms
                .saturating_add((BUCKETS * BUCKETS * BUCKETS - 1) as u64);
            let target_ms = due_ms.min(clamped_ms);
            let b = ((target_ms >> 12) as usize) & (BUCKETS - 1);
            self.slots[slot_idx as usize].next = self.l2[b];
            self.l2[b] = slot_idx;
        }
    }

    fn drain_l0_bucket(&mut self, bucket: usize, now_ns: u64, out: &mut SliceWriter<'_, TimerTag>) {
        let mut cur = self.l0[bucket];
        self.l0[bucket] = NONE;
        let mut touched_min = false;
        let mut overflow_head = NONE;

        while cur != NONE {
            let slot_idx = cur as usize;
            let next = self.slots[slot_idx].next;
            let slot = self.slots[slot_idx];
            if !slot.active {
                self.release_slot(cur);
            } else if slot.deadline_ns <= now_ns {
                if !out.is_full() {
                    if self.min_deadline_ns == Some(slot.deadline_ns) {
                        touched_min = true;
                    }
                    self.slots[slot_idx].active = false;
                    self.clear_occupied(slot_idx);
                    self.active_count = self.active_count.saturating_sub(1);
                    let pushed = out.push(slot.tag);
                    debug_assert!(pushed);
                    self.release_slot(cur);
                } else {
                    // Output slice full: preserve slot in current L0 bucket for the next poll.
                    self.slots[slot_idx].next = overflow_head;
                    overflow_head = cur;
                }
            } else {
                self.insert_into_bucket(cur, slot.deadline_ns);
            }
            cur = next;
        }

        if overflow_head != NONE {
            let mut tail = overflow_head;
            while self.slots[tail as usize].next != NONE {
                tail = self.slots[tail as usize].next;
            }
            self.slots[tail as usize].next = self.l0[bucket];
            self.l0[bucket] = overflow_head;
        }

        if touched_min {
            self.recompute_min_deadline();
        }
    }

    fn cascade_l1(&mut self, bucket: usize) {
        let mut cur = self.l1[bucket];
        self.l1[bucket] = NONE;
        while cur != NONE {
            let next = self.slots[cur as usize].next;
            if self.slots[cur as usize].active {
                let deadline = self.slots[cur as usize].deadline_ns;
                self.insert_into_bucket(cur, deadline);
            } else {
                self.release_slot(cur);
            }
            cur = next;
        }
    }

    fn cascade_l2(&mut self, bucket: usize) {
        let mut cur = self.l2[bucket];
        self.l2[bucket] = NONE;
        while cur != NONE {
            let next = self.slots[cur as usize].next;
            if self.slots[cur as usize].active {
                let deadline = self.slots[cur as usize].deadline_ns;
                self.insert_into_bucket(cur, deadline);
            } else {
                self.release_slot(cur);
            }
            cur = next;
        }
    }

    fn release_slot(&mut self, idx: u16) {
        self.slots[idx as usize].next = self.free_head;
        self.free_head = idx;
    }
}
