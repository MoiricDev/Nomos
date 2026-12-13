//! Fresh Sans-I/O Bench-48 chunk 07 (Scheduling, Queues & Admission: tasks 24..27).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_07: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-24",
        split: SansIoSplit::Holdout,
        mechanism: "weighted_deficit_round_robin",
        struct_name: "WeightedFairDeficit",
        fn_name: "pick_next",
        user_prompt: "Pure-Rust Sans-I/O task (2-queue deficit round-robin byte scheduler):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DrrPick { SendA, SendB, Idle }
pub struct WeightedFairDeficit { pub q_a: usize, pub q_b: usize, pub def_a: usize, pub def_b: usize, pub quantum_a: usize, pub quantum_b: usize, pub pkt_bytes: usize, pub turn_a: bool }
```
Implement `pub fn pick_next(&mut self) -> DrrPick`:
- If `q_a == 0 && q_b == 0`: `def_a = 0; def_b = 0; return Idle;`.
- Try up to 4 rounds: if `turn_a`: set `turn_a = false`; if `q_a > 0`: `if def_a < pkt_bytes { def_a += quantum_a; }`; if `def_a >= pkt_bytes { def_a -= pkt_bytes; q_a -= 1; return SendA; }`.
  Else (`!turn_a`): set `turn_a = true`; if `q_b > 0`: `if def_b < pkt_bytes { def_b += quantum_b; }`; if `def_b >= pkt_bytes { def_b -= pkt_bytes; q_b -= 1; return SendB; }`.
- If still none after 4 steps, return `Idle`.
Output ONLY `pub fn pick_next(&mut self) -> DrrPick { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum DrrPick { SendA, SendB, Idle }
#[allow(dead_code)] pub struct WeightedFairDeficit { pub q_a: usize, pub q_b: usize, pub def_a: usize, pub def_b: usize, pub quantum_a: usize, pub quantum_b: usize, pub pkt_bytes: usize, pub turn_a: bool }",
        gold_fn: "pub fn pick_next(&mut self) -> DrrPick {
    if self.q_a == 0 && self.q_b == 0 {
        self.def_a = 0;
        self.def_b = 0;
        return DrrPick::Idle;
    }
    for _ in 0..4 {
        if self.turn_a {
            if self.q_a > 0 {
                if self.def_a < self.pkt_bytes {
                    self.def_a += self.quantum_a;
                }
                if self.def_a >= self.pkt_bytes {
                    self.def_a -= self.pkt_bytes;
                    self.q_a -= 1;
                    self.turn_a = false;
                    return DrrPick::SendA;
                }
            }
            self.turn_a = false;
        } else {
            if self.q_b > 0 {
                if self.def_b < self.pkt_bytes {
                    self.def_b += self.quantum_b;
                }
                if self.def_b >= self.pkt_bytes {
                    self.def_b -= self.pkt_bytes;
                    self.q_b -= 1;
                    self.turn_a = true;
                    return DrrPick::SendB;
                }
            }
            self.turn_a = true;
        }
    }
    DrrPick::Idle
}",
        held_out_tests: "#[test] fn test_drr_scheduler() {
    let mut d = WeightedFairDeficit { q_a: 2, q_b: 2, def_a: 0, def_b: 0, quantum_a: 100, quantum_b: 200, pkt_bytes: 150, turn_a: true };
    assert_eq!(d.pick_next(), DrrPick::SendB);
    assert_eq!(d.pick_next(), DrrPick::SendA);
    assert_eq!(d.pick_next(), DrrPick::SendB);
    assert_eq!(d.pick_next(), DrrPick::SendA);
    assert_eq!(d.pick_next(), DrrPick::Idle);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-25",
        split: SansIoSplit::Holdout,
        mechanism: "priority_tiered_load_shedder",
        struct_name: "PriorityLoadShedder",
        fn_name: "admit",
        user_prompt: "Pure-Rust Sans-I/O task (tiered priority load shedder):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReqClass { Critical, Normal, Bulk }
pub struct PriorityLoadShedder { pub in_queue: u32, pub bulk_cap: u32, pub normal_cap: u32, pub hard_cap: u32 }
```
Implement `pub fn admit(&mut self, cls: ReqClass) -> bool`:
- `Bulk` admitted iff `in_queue < bulk_cap`; `Normal` admitted iff `in_queue < normal_cap`; `Critical` admitted iff `in_queue < hard_cap`.
- If admitted, advance `self.in_queue` by 1 and emit `true`, otherwise deny with `false`.
Output ONLY `pub fn admit(&mut self, cls: ReqClass) -> bool { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ReqClass { Critical, Normal, Bulk }
#[allow(dead_code)] pub struct PriorityLoadShedder { pub in_queue: u32, pub bulk_cap: u32, pub normal_cap: u32, pub hard_cap: u32 }",
        gold_fn: "pub fn admit(&mut self, cls: ReqClass) -> bool {
    let cap = match cls {
        ReqClass::Bulk => self.bulk_cap,
        ReqClass::Normal => self.normal_cap,
        ReqClass::Critical => self.hard_cap,
    };
    if self.in_queue < cap {
        self.in_queue += 1;
        true
    } else {
        false
    }
}",
        held_out_tests: "#[test] fn test_priority_load_shedder() {
    let mut s = PriorityLoadShedder { in_queue: 1, bulk_cap: 2, normal_cap: 3, hard_cap: 4 };
    assert!(s.admit(ReqClass::Bulk));
    assert!(!s.admit(ReqClass::Bulk));
    assert!(s.admit(ReqClass::Normal));
    assert!(!s.admit(ReqClass::Normal));
    assert!(s.admit(ReqClass::Critical));
    assert!(!s.admit(ReqClass::Critical));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-26",
        split: SansIoSplit::Holdout,
        mechanism: "aimd_concurrency_limiter",
        struct_name: "ConcurrencyLimiter",
        fn_name: "record_sample",
        user_prompt: "Pure-Rust Sans-I/O task (latency-gradient AIMD concurrency limit controller):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SampleStatus { OkLatency(u64), DroppedOrTimeout }
pub struct ConcurrencyLimiter { pub limit: u32, pub min_limit: u32, pub max_limit: u32, pub target_rtt_us: u64 }
```
Implement `pub fn record_sample(&mut self, st: SampleStatus) -> u32`:
- `DroppedOrTimeout`: `self.limit = (self.limit * 3 / 4).max(self.min_limit)`.
- `OkLatency(rtt)`: if `rtt <= self.target_rtt_us` { `self.limit = (self.limit + 1).min(self.max_limit);` } else if `rtt > self.target_rtt_us.saturating_mul(2)` { `self.limit = (self.limit.saturating_sub(1)).max(self.min_limit);` }.
- Return `self.limit`.
Output ONLY `pub fn record_sample(&mut self, st: SampleStatus) -> u32 { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum SampleStatus { OkLatency(u64), DroppedOrTimeout }
#[allow(dead_code)] pub struct ConcurrencyLimiter { pub limit: u32, pub min_limit: u32, pub max_limit: u32, pub target_rtt_us: u64 }",
        gold_fn: "pub fn record_sample(&mut self, st: SampleStatus) -> u32 {
    match st {
        SampleStatus::DroppedOrTimeout => {
            self.limit = (self.limit * 3 / 4).max(self.min_limit);
        }
        SampleStatus::OkLatency(rtt) => {
            if rtt <= self.target_rtt_us {
                self.limit = (self.limit + 1).min(self.max_limit);
            } else if rtt > self.target_rtt_us.saturating_mul(2) {
                self.limit = self.limit.saturating_sub(1).max(self.min_limit);
            }
        }
    }
    self.limit
}",
        held_out_tests: "#[test] fn test_concurrency_limiter() {
    let mut c = ConcurrencyLimiter { limit: 8, min_limit: 2, max_limit: 16, target_rtt_us: 100 };
    assert_eq!(c.record_sample(SampleStatus::OkLatency(90)), 9);
    assert_eq!(c.record_sample(SampleStatus::OkLatency(150)), 9);
    assert_eq!(c.record_sample(SampleStatus::OkLatency(250)), 8);
    assert_eq!(c.record_sample(SampleStatus::DroppedOrTimeout), 6);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-27",
        split: SansIoSplit::Holdout,
        mechanism: "two_phase_slot_reservation",
        struct_name: "SlotReservation",
        fn_name: "apply",
        user_prompt: "Pure-Rust Sans-I/O task (two-phase reserve/commit/abort capacity ledger):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResCmd { Reserve(u64), Commit(u64), Abort(u64), Release(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResOutcome { Ok { used: u64, reserved: u64 }, InsufficientCapacity, InvalidCount }
pub struct SlotReservation { pub total: u64, pub used: u64, pub reserved: u64 }
```
Implement `pub fn apply(&mut self, cmd: ResCmd) -> ResOutcome`:
- `Reserve(n)`: if `used.saturating_add(reserved).saturating_add(n) > total` return `InsufficientCapacity`; else `reserved += n`.
- `Commit(n)`: if `n > reserved` return `InvalidCount`; else `reserved -= n; used += n`.
- `Abort(n)`: if `n > reserved` return `InvalidCount`; else `reserved -= n`.
- `Release(n)`: if `n > used` return `InvalidCount`; else `used -= n`.
- Return `Ok { used: self.used, reserved: self.reserved }`.
Output ONLY `pub fn apply(&mut self, cmd: ResCmd) -> ResOutcome { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ResCmd { Reserve(u64), Commit(u64), Abort(u64), Release(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ResOutcome { Ok { used: u64, reserved: u64 }, InsufficientCapacity, InvalidCount }
#[allow(dead_code)] pub struct SlotReservation { pub total: u64, pub used: u64, pub reserved: u64 }",
        gold_fn: "pub fn apply(&mut self, cmd: ResCmd) -> ResOutcome {
    match cmd {
        ResCmd::Reserve(n) => {
            if self.used.saturating_add(self.reserved).saturating_add(n) > self.total {
                return ResOutcome::InsufficientCapacity;
            }
            self.reserved += n;
        }
        ResCmd::Commit(n) => {
            if n > self.reserved {
                return ResOutcome::InvalidCount;
            }
            self.reserved -= n;
            self.used += n;
        }
        ResCmd::Abort(n) => {
            if n > self.reserved {
                return ResOutcome::InvalidCount;
            }
            self.reserved -= n;
        }
        ResCmd::Release(n) => {
            if n > self.used {
                return ResOutcome::InvalidCount;
            }
            self.used -= n;
        }
    }
    ResOutcome::Ok { used: self.used, reserved: self.reserved }
}",
        held_out_tests: "#[test] fn test_slot_reservation() {
    let mut r = SlotReservation { total: 10, used: 0, reserved: 0 };
    assert_eq!(r.apply(ResCmd::Reserve(6)), ResOutcome::Ok { used: 0, reserved: 6 });
    assert_eq!(r.apply(ResCmd::Reserve(5)), ResOutcome::InsufficientCapacity);
    assert_eq!(r.apply(ResCmd::Commit(4)), ResOutcome::Ok { used: 4, reserved: 2 });
    assert_eq!(r.apply(ResCmd::Abort(2)), ResOutcome::Ok { used: 4, reserved: 0 });
    assert_eq!(r.apply(ResCmd::Release(5)), ResOutcome::InvalidCount);
    assert_eq!(r.apply(ResCmd::Release(4)), ResOutcome::Ok { used: 0, reserved: 0 });
}",
    },
];
