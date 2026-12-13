//! Pure-Rust Sans-I/O tasks chunk A.
#![forbid(unsafe_code)]

use super::sansio_swe::{SansIoSplit, SansIoTask};

pub const HOLDOUT_SANSIO_A: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-ho-00",
        split: SansIoSplit::Holdout,
        mechanism: "framing_backpressure",
        struct_name: "CodecWriteBuffer",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (framing backpressure):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BufSignal { Push(u32), Drain(u32) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BufOut { Ready, Stalled, Resumed, Dropped }
pub struct CodecWriteBuffer { pub queued_bytes: u32, pub cap_bytes: u32, pub watermark_bytes: u32, pub stalled: bool }
```
Implement `pub fn step(&mut self, sig: BufSignal) -> BufOut`:
- `Push(n)`: if `n == 0`, return `Stalled` if `stalled` else `Ready`; if `queued_bytes.saturating_add(n) > cap_bytes`, return `Dropped` (unchanged state); else add `n` to `queued_bytes`, if `queued_bytes >= watermark_bytes` set `stalled = true`; return `Stalled` if `stalled` else `Ready`.
- `Drain(n)`: `queued_bytes = queued_bytes.saturating_sub(n)`; if `stalled && queued_bytes.saturating_mul(2) <= watermark_bytes`, set `stalled = false` and return `Resumed`; else return `Stalled` if `stalled` else `Ready`.
Doc tests: `cap=100,watermark=60`: `Push(60)`->`Stalled`; `Push(41)`->`Dropped`; `Drain(30)`->`Resumed`.
Output ONLY `pub fn step(&mut self, sig: BufSignal) -> BufOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum BufSignal { Push(u32), Drain(u32) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum BufOut { Ready, Stalled, Resumed, Dropped }
#[allow(dead_code)] pub struct CodecWriteBuffer { pub queued_bytes: u32, pub cap_bytes: u32, pub watermark_bytes: u32, pub stalled: bool }",
        gold_fn: "pub fn step(&mut self, sig: BufSignal) -> BufOut {
    match sig {
        BufSignal::Push(n) => {
            if n > 0 {
                if self.queued_bytes.saturating_add(n) > self.cap_bytes {
                    return BufOut::Dropped;
                }
                self.queued_bytes += n;
                if self.queued_bytes >= self.watermark_bytes {
                    self.stalled = true;
                }
            }
            if self.stalled { BufOut::Stalled } else { BufOut::Ready }
        }
        BufSignal::Drain(n) => {
            self.queued_bytes = self.queued_bytes.saturating_sub(n);
            if self.stalled && self.queued_bytes.saturating_mul(2) <= self.watermark_bytes {
                self.stalled = false;
                BufOut::Resumed
            } else if self.stalled {
                BufOut::Stalled
            } else {
                BufOut::Ready
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_ho_backpressure() {
    let mut b = CodecWriteBuffer { queued_bytes: 0, cap_bytes: 100, watermark_bytes: 60, stalled: false };
    assert_eq!(b.step(BufSignal::Push(0)), BufOut::Ready);
    assert_eq!(b.step(BufSignal::Push(60)), BufOut::Stalled);
    assert_eq!(b.step(BufSignal::Push(41)), BufOut::Dropped);
    assert_eq!(b.queued_bytes, 60);
    assert_eq!(b.step(BufSignal::Drain(29)), BufOut::Stalled);
    assert_eq!(b.step(BufSignal::Drain(1)), BufOut::Resumed);
    assert!(!b.stalled && b.queued_bytes == 30);
}",
    },
    SansIoTask {
        task_id: "sansio-ho-01",
        split: SansIoSplit::Holdout,
        mechanism: "eof_drain",
        struct_name: "StreamEofReader",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (EOF drain):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadOp { RecvData(u16), MarkEof, Take(u16) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadRes { Buffering, Delivered(u16), Complete, ErrorClosed }
pub struct StreamEofReader { pub pending: u16, pub got_eof: bool, pub finished: bool }
```
Implement `pub fn step(&mut self, op: ReadOp) -> ReadRes`:
- If `finished`, return `ErrorClosed`.
- `RecvData(n)`: if `got_eof` return `ErrorClosed`; `pending = pending.saturating_add(n)`; return `Buffering`.
- `MarkEof`: `got_eof = true`; if `pending == 0` { `finished = true; Complete` } else { `Buffering` }.
- `Take(n)`: if `pending == 0` { if `got_eof` { `finished = true; Complete` } else { `Buffering` } } else if `n == 0` { `Buffering` } else { `let take = if got_eof { n.min(pending) } else if pending >= n { n } else { return Buffering; }; pending -= take; if got_eof && pending == 0 { finished = true; }; Delivered(take)` }.
Output ONLY `pub fn step(&mut self, op: ReadOp) -> ReadRes { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ReadOp { RecvData(u16), MarkEof, Take(u16) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ReadRes { Buffering, Delivered(u16), Complete, ErrorClosed }
#[allow(dead_code)] pub struct StreamEofReader { pub pending: u16, pub got_eof: bool, pub finished: bool }",
        gold_fn: "pub fn step(&mut self, op: ReadOp) -> ReadRes {
    if self.finished {
        return ReadRes::ErrorClosed;
    }
    match op {
        ReadOp::RecvData(n) => {
            if self.got_eof {
                ReadRes::ErrorClosed
            } else {
                self.pending = self.pending.saturating_add(n);
                ReadRes::Buffering
            }
        }
        ReadOp::MarkEof => {
            self.got_eof = true;
            if self.pending == 0 {
                self.finished = true;
                ReadRes::Complete
            } else {
                ReadRes::Buffering
            }
        }
        ReadOp::Take(n) => {
            if self.pending == 0 {
                if self.got_eof {
                    self.finished = true;
                    ReadRes::Complete
                } else {
                    ReadRes::Buffering
                }
            } else if n == 0 || (!self.got_eof && self.pending < n) {
                ReadRes::Buffering
            } else {
                let take = n.min(self.pending);
                self.pending -= take;
                if self.got_eof && self.pending == 0 {
                    self.finished = true;
                }
                ReadRes::Delivered(take)
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_ho_eof_drain() {
    let mut s = StreamEofReader { pending: 0, got_eof: false, finished: false };
    assert_eq!(s.step(ReadOp::RecvData(5)), ReadRes::Buffering);
    assert_eq!(s.step(ReadOp::Take(8)), ReadRes::Buffering);
    assert_eq!(s.step(ReadOp::MarkEof), ReadRes::Buffering);
    assert_eq!(s.step(ReadOp::Take(8)), ReadRes::Delivered(5));
    assert!(s.finished);
    assert_eq!(s.step(ReadOp::Take(1)), ReadRes::ErrorClosed);
}",
    },
    SansIoTask {
        task_id: "sansio-ho-02",
        split: SansIoSplit::Holdout,
        mechanism: "epoch_fencing",
        struct_name: "LeaseTokenGuard",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (epoch fencing):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaseEvt { Mutate { term: u64, owner: u32 }, Grant { term: u64, owner: u32 }, Revoke(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaseDecision { Commit, StaleTerm, OwnerMismatch, Revoked }
pub struct LeaseTokenGuard { pub term: u64, pub owner_id: u32, pub revoked: bool }
```
Implement `pub fn step(&mut self, ev: LeaseEvt) -> LeaseDecision`:
- `Grant { term, owner }`: if `term <= self.term`, return `StaleTerm`; else `self.term = term; self.owner_id = owner; self.revoked = false; Commit`.
- `Revoke(t)`: if `t < self.term`, return `StaleTerm`; else `self.term = t; self.revoked = true; Revoked`.
- `Mutate { term, owner }`: if `revoked` return `Revoked`; if `term != self.term` return `StaleTerm`; if `owner != self.owner_id` return `OwnerMismatch`; else `Commit`.
Output ONLY `pub fn step(&mut self, ev: LeaseEvt) -> LeaseDecision { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum LeaseEvt { Mutate { term: u64, owner: u32 }, Grant { term: u64, owner: u32 }, Revoke(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum LeaseDecision { Commit, StaleTerm, OwnerMismatch, Revoked }
#[allow(dead_code)] pub struct LeaseTokenGuard { pub term: u64, pub owner_id: u32, pub revoked: bool }",
        gold_fn: "pub fn step(&mut self, ev: LeaseEvt) -> LeaseDecision {
    match ev {
        LeaseEvt::Grant { term, owner } => {
            if term <= self.term {
                LeaseDecision::StaleTerm
            } else {
                self.term = term;
                self.owner_id = owner;
                self.revoked = false;
                LeaseDecision::Commit
            }
        }
        LeaseEvt::Revoke(t) => {
            if t < self.term {
                LeaseDecision::StaleTerm
            } else {
                self.term = t;
                self.revoked = true;
                LeaseDecision::Revoked
            }
        }
        LeaseEvt::Mutate { term, owner } => {
            if self.revoked {
                LeaseDecision::Revoked
            } else if term != self.term {
                LeaseDecision::StaleTerm
            } else if owner != self.owner_id {
                LeaseDecision::OwnerMismatch
            } else {
                LeaseDecision::Commit
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_ho_epoch() {
    let mut g = LeaseTokenGuard { term: 1, owner_id: 10, revoked: false };
    assert_eq!(g.step(LeaseEvt::Mutate { term: 1, owner: 10 }), LeaseDecision::Commit);
    assert_eq!(g.step(LeaseEvt::Mutate { term: 1, owner: 11 }), LeaseDecision::OwnerMismatch);
    assert_eq!(g.step(LeaseEvt::Mutate { term: 2, owner: 10 }), LeaseDecision::StaleTerm);
    assert_eq!(g.step(LeaseEvt::Revoke(0)), LeaseDecision::StaleTerm);
    assert_eq!(g.step(LeaseEvt::Revoke(2)), LeaseDecision::Revoked);
    assert_eq!(g.step(LeaseEvt::Mutate { term: 2, owner: 10 }), LeaseDecision::Revoked);
    assert_eq!(g.step(LeaseEvt::Grant { term: 3, owner: 20 }), LeaseDecision::Commit);
    assert_eq!(g.step(LeaseEvt::Mutate { term: 3, owner: 20 }), LeaseDecision::Commit);
}",
    },
    SansIoTask {
        task_id: "sansio-ho-03",
        split: SansIoSplit::Holdout,
        mechanism: "retry_backoff_cap",
        struct_name: "ReconnectTimer",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (retry backoff cap):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackoffDecision { Schedule(u32), GiveUp, Connected }
pub struct ReconnectTimer { pub floor_ms: u32, pub ceiling_ms: u32, pub failures: u8, pub limit: u8, pub jitter_salt: u32 }
```
Implement `pub fn step(&mut self, ok: bool) -> BackoffDecision`:
- If `ok`: `failures = 0`; return `Connected`.
- If `failures >= limit`: return `GiveUp`.
- Else: `base = floor_ms.saturating_mul(1u32 << (failures.min(15) as u32)).min(ceiling_ms)`, `jitter = jitter_salt % ((base / 4) + 1)`, `delay = base.saturating_add(jitter).min(ceiling_ms)`, `failures += 1`, return `Schedule(delay)`.
Output ONLY `pub fn step(&mut self, ok: bool) -> BackoffDecision { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum BackoffDecision { Schedule(u32), GiveUp, Connected }
#[allow(dead_code)] pub struct ReconnectTimer { pub floor_ms: u32, pub ceiling_ms: u32, pub failures: u8, pub limit: u8, pub jitter_salt: u32 }",
        gold_fn: "pub fn step(&mut self, ok: bool) -> BackoffDecision {
    if ok {
        self.failures = 0;
        return BackoffDecision::Connected;
    }
    if self.failures >= self.limit {
        return BackoffDecision::GiveUp;
    }
    let base = self.floor_ms.saturating_mul(1u32 << (self.failures.min(15) as u32)).min(self.ceiling_ms);
    let jitter = self.jitter_salt % ((base / 4) + 1);
    let delay = base.saturating_add(jitter).min(self.ceiling_ms);
    self.failures += 1;
    BackoffDecision::Schedule(delay)
}",
        held_out_tests: "#[test] fn test_ho_backoff() {
    let mut t = ReconnectTimer { floor_ms: 40, ceiling_ms: 100, failures: 0, limit: 3, jitter_salt: 7 };
    assert_eq!(t.step(false), BackoffDecision::Schedule(47));
    assert_eq!(t.step(false), BackoffDecision::Schedule(87));
    assert_eq!(t.step(false), BackoffDecision::Schedule(100));
    assert_eq!(t.step(false), BackoffDecision::GiveUp);
    assert_eq!(t.step(true), BackoffDecision::Connected);
    assert_eq!(t.failures, 0);
}",
    },
];
