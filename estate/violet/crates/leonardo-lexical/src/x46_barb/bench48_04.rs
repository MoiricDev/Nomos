//! Fresh Sans-I/O Bench-48 chunk 04 (RPC, Multiplexing & Cancellation: tasks 12..15).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_04: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-12",
        split: SansIoSplit::Holdout,
        mechanism: "mux_parity_stream_allocator",
        struct_name: "MuxStreamAlloc",
        fn_name: "open_or_accept",
        user_prompt: "Pure-Rust Sans-I/O task (HTTP/2-style parity stream ID allocator):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StreamCmd { OpenLocal, AcceptRemote(u64), CloseRemote }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StreamRes { Opened(u64), Accepted, RejectedParity, RejectedOrder, LimitExceeded }
pub struct MuxStreamAlloc { pub is_client: bool, pub next_local: u64, pub last_remote: u64, pub active_remote: u32, pub max_remote: u32 }
```
Implement `pub fn open_or_accept(&mut self, cmd: StreamCmd) -> StreamRes`:
- `OpenLocal`: allocate `id = next_local; next_local += 2;` return `Opened(id)`.
- `CloseRemote`: `active_remote = active_remote.saturating_sub(1); Accepted`.
- `AcceptRemote(id)`: expected remote parity is `(id & 1) == u64::from(self.is_client)`? Wait: if `is_client` is true, remote is server so remote parity must be EVEN (`id % 2 == 0`); if `is_client` is false, remote is client so remote parity must be ODD (`id % 2 == 1`). If `id == 0` or parity mismatches, return `RejectedParity`. If `id <= last_remote`, return `RejectedOrder`. If `active_remote >= max_remote`, return `LimitExceeded`. Else `last_remote = id; active_remote += 1; Accepted`.
Output ONLY `pub fn open_or_accept(&mut self, cmd: StreamCmd) -> StreamRes { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum StreamCmd { OpenLocal, AcceptRemote(u64), CloseRemote }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum StreamRes { Opened(u64), Accepted, RejectedParity, RejectedOrder, LimitExceeded }
#[allow(dead_code)] pub struct MuxStreamAlloc { pub is_client: bool, pub next_local: u64, pub last_remote: u64, pub active_remote: u32, pub max_remote: u32 }",
        gold_fn: "pub fn open_or_accept(&mut self, cmd: StreamCmd) -> StreamRes {
    match cmd {
        StreamCmd::OpenLocal => {
            let id = self.next_local;
            self.next_local += 2;
            StreamRes::Opened(id)
        }
        StreamCmd::CloseRemote => {
            self.active_remote = self.active_remote.saturating_sub(1);
            StreamRes::Accepted
        }
        StreamCmd::AcceptRemote(id) => {
            let want_odd = !self.is_client;
            if id == 0 || ((id % 2 == 1) != want_odd) {
                return StreamRes::RejectedParity;
            }
            if id <= self.last_remote {
                return StreamRes::RejectedOrder;
            }
            if self.active_remote >= self.max_remote {
                return StreamRes::LimitExceeded;
            }
            self.last_remote = id;
            self.active_remote += 1;
            StreamRes::Accepted
        }
    }
}",
        held_out_tests: "#[test] fn test_mux_stream_alloc() {
    let mut c = MuxStreamAlloc { is_client: true, next_local: 1, last_remote: 0, active_remote: 0, max_remote: 1 };
    assert_eq!(c.open_or_accept(StreamCmd::OpenLocal), StreamRes::Opened(1));
    assert_eq!(c.open_or_accept(StreamCmd::OpenLocal), StreamRes::Opened(3));
    assert_eq!(c.open_or_accept(StreamCmd::AcceptRemote(5)), StreamRes::RejectedParity);
    assert_eq!(c.open_or_accept(StreamCmd::AcceptRemote(2)), StreamRes::Accepted);
    assert_eq!(c.open_or_accept(StreamCmd::AcceptRemote(2)), StreamRes::RejectedOrder);
    assert_eq!(c.open_or_accept(StreamCmd::AcceptRemote(4)), StreamRes::LimitExceeded);
    assert_eq!(c.open_or_accept(StreamCmd::CloseRemote), StreamRes::Accepted);
    assert_eq!(c.open_or_accept(StreamCmd::AcceptRemote(4)), StreamRes::Accepted);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-13",
        split: SansIoSplit::Holdout,
        mechanism: "deadline_cancel_latch",
        struct_name: "CancelTokenLatch",
        fn_name: "poll",
        user_prompt: "Pure-Rust Sans-I/O task (structured concurrency cancel/deadline latch):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CancelCause { Active, CancelledExplicit, DeadlineExpired, Completed }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LatchEvt { Tick(u64), Cancel, Finish }
pub struct CancelTokenLatch { pub deadline_ms: u64, pub cause: CancelCause }
```
Implement `pub fn poll(&mut self, ev: LatchEvt) -> CancelCause`:
- Once `cause != Active`, state is latched and must never change.
- If `Active`: `Finish` -> `Completed`; `Cancel` -> `CancelledExplicit`; `Tick(now)` -> if `now >= deadline_ms` `DeadlineExpired` else `Active`. Return `self.cause`.
Output ONLY `pub fn poll(&mut self, ev: LatchEvt) -> CancelCause { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CancelCause { Active, CancelledExplicit, DeadlineExpired, Completed }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum LatchEvt { Tick(u64), Cancel, Finish }
#[allow(dead_code)] pub struct CancelTokenLatch { pub deadline_ms: u64, pub cause: CancelCause }",
        gold_fn: "pub fn poll(&mut self, ev: LatchEvt) -> CancelCause {
    if self.cause != CancelCause::Active {
        return self.cause;
    }
    self.cause = match ev {
        LatchEvt::Finish => CancelCause::Completed,
        LatchEvt::Cancel => CancelCause::CancelledExplicit,
        LatchEvt::Tick(now) => {
            if now >= self.deadline_ms { CancelCause::DeadlineExpired } else { CancelCause::Active }
        }
    };
    self.cause
}",
        held_out_tests: "#[test] fn test_cancel_latch() {
    let mut l = CancelTokenLatch { deadline_ms: 100, cause: CancelCause::Active };
    assert_eq!(l.poll(LatchEvt::Tick(99)), CancelCause::Active);
    assert_eq!(l.poll(LatchEvt::Tick(100)), CancelCause::DeadlineExpired);
    assert_eq!(l.poll(LatchEvt::Finish), CancelCause::DeadlineExpired);
    let mut l2 = CancelTokenLatch { deadline_ms: 100, cause: CancelCause::Active };
    assert_eq!(l2.poll(LatchEvt::Finish), CancelCause::Completed);
    assert_eq!(l2.poll(LatchEvt::Cancel), CancelCause::Completed);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-14",
        split: SansIoSplit::Holdout,
        mechanism: "hedged_rpc_winner_latch",
        struct_name: "HedgeRequestFsm",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (hedged tail-latency RPC FSM):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HedgeEvt { Tick(u64), OkReply(u8), ErrReply(u8) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HedgeAction { Wait, LaunchBackup, AcceptWinner(u8), AllFailed }
pub struct HedgeRequestFsm { pub hedge_at_ms: u64, pub backup_sent: bool, pub winner: Option<u8>, pub failures: u8 }
```
Implement `pub fn step(&mut self, ev: HedgeEvt) -> HedgeAction`:
- If `winner.is_some()`, return `Wait` (ignore late replies).
- `OkReply(id)`: `winner = Some(id); AcceptWinner(id)`.
- `ErrReply(_)`: `failures += 1`; let `max_att = if backup_sent { 2 } else { 1 }`; if `failures >= max_att` { if `!backup_sent` { `backup_sent = true; LaunchBackup` } else { `AllFailed` } } else `Wait`.
- `Tick(now)`: if `!backup_sent && now >= hedge_at_ms` { `backup_sent = true; LaunchBackup` } else `Wait`.
Output ONLY `pub fn step(&mut self, ev: HedgeEvt) -> HedgeAction { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum HedgeEvt { Tick(u64), OkReply(u8), ErrReply(u8) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum HedgeAction { Wait, LaunchBackup, AcceptWinner(u8), AllFailed }
#[allow(dead_code)] pub struct HedgeRequestFsm { pub hedge_at_ms: u64, pub backup_sent: bool, pub winner: Option<u8>, pub failures: u8 }",
        gold_fn: "pub fn step(&mut self, ev: HedgeEvt) -> HedgeAction {
    if self.winner.is_some() {
        return HedgeAction::Wait;
    }
    match ev {
        HedgeEvt::OkReply(id) => {
            self.winner = Some(id);
            HedgeAction::AcceptWinner(id)
        }
        HedgeEvt::ErrReply(_) => {
            self.failures += 1;
            let max_att = if self.backup_sent { 2 } else { 1 };
            if self.failures >= max_att {
                if !self.backup_sent {
                    self.backup_sent = true;
                    HedgeAction::LaunchBackup
                } else {
                    HedgeAction::AllFailed
                }
            } else {
                HedgeAction::Wait
            }
        }
        HedgeEvt::Tick(now) => {
            if !self.backup_sent && now >= self.hedge_at_ms {
                self.backup_sent = true;
                HedgeAction::LaunchBackup
            } else {
                HedgeAction::Wait
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_hedge_request() {
    let mut h = HedgeRequestFsm { hedge_at_ms: 50, backup_sent: false, winner: None, failures: 0 };
    assert_eq!(h.step(HedgeEvt::Tick(49)), HedgeAction::Wait);
    assert_eq!(h.step(HedgeEvt::Tick(50)), HedgeAction::LaunchBackup);
    assert_eq!(h.step(HedgeEvt::ErrReply(0)), HedgeAction::Wait);
    assert_eq!(h.step(HedgeEvt::OkReply(1)), HedgeAction::AcceptWinner(1));
    assert_eq!(h.step(HedgeEvt::OkReply(0)), HedgeAction::Wait);
    let mut h2 = HedgeRequestFsm { hedge_at_ms: 50, backup_sent: false, winner: None, failures: 0 };
    assert_eq!(h2.step(HedgeEvt::ErrReply(0)), HedgeAction::LaunchBackup);
    assert_eq!(h2.step(HedgeEvt::ErrReply(1)), HedgeAction::AllFailed);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-15",
        split: SansIoSplit::Holdout,
        mechanism: "outbound_batch_coalescer",
        struct_name: "BatchCoalescer",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (size/count/time outbound batch coalescer):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatchIn { AddItem { bytes: usize, now_ms: u64 }, Tick(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatchOut { Accumulate, Flush(usize, usize), OversizeItem }
pub struct BatchCoalescer { pub items: usize, pub bytes: usize, pub max_items: usize, pub max_bytes: usize, pub max_delay_ms: u64, pub opened_at_ms: Option<u64> }
```
Implement `pub fn step(&mut self, ev: BatchIn) -> BatchOut`:
- `AddItem { bytes: sz, now_ms }`: if `sz > max_bytes`, return `OversizeItem`.
  If `self.items > 0 && (self.items + 1 > max_items || self.bytes + sz > max_bytes)`: flush existing `(c, b) = (self.items, self.bytes)`, start new batch `self.items = 1; self.bytes = sz; self.opened_at_ms = Some(now_ms); return Flush(c, b)`.
  Else add `self.items += 1; self.bytes += sz; if self.opened_at_ms.is_none() { self.opened_at_ms = Some(now_ms); }`; if `self.items == max_items || self.bytes == max_bytes`, flush and reset to `(0, 0, None)`, returning `Flush(c, b)`; else `Accumulate`.
- `Tick(now)`: inspect `self.opened_at_ms`; when `Some(t0)` is set with `self.items > 0` and `now.saturating_sub(t0) >= max_delay_ms`, reset `(0, 0, None)` and flush `(c, b)`; otherwise stay `Accumulate`.
Output ONLY `pub fn step(&mut self, ev: BatchIn) -> BatchOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum BatchIn { AddItem { bytes: usize, now_ms: u64 }, Tick(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum BatchOut { Accumulate, Flush(usize, usize), OversizeItem }
#[allow(dead_code)] pub struct BatchCoalescer { pub items: usize, pub bytes: usize, pub max_items: usize, pub max_bytes: usize, pub max_delay_ms: u64, pub opened_at_ms: Option<u64> }",
        gold_fn: "pub fn step(&mut self, ev: BatchIn) -> BatchOut {
    match ev {
        BatchIn::AddItem { bytes: sz, now_ms } => {
            if sz > self.max_bytes {
                return BatchOut::OversizeItem;
            }
            if self.items > 0 && (self.items + 1 > self.max_items || self.bytes + sz > self.max_bytes) {
                let out = BatchOut::Flush(self.items, self.bytes);
                self.items = 1;
                self.bytes = sz;
                self.opened_at_ms = Some(now_ms);
                return out;
            }
            self.items += 1;
            self.bytes += sz;
            if self.opened_at_ms.is_none() {
                self.opened_at_ms = Some(now_ms);
            }
            if self.items == self.max_items || self.bytes == self.max_bytes {
                let out = BatchOut::Flush(self.items, self.bytes);
                self.items = 0;
                self.bytes = 0;
                self.opened_at_ms = None;
                out
            } else {
                BatchOut::Accumulate
            }
        }
        BatchIn::Tick(now) => {
            if let Some(t0) = self.opened_at_ms && self.items > 0 && now.saturating_sub(t0) >= self.max_delay_ms {
                let out = BatchOut::Flush(self.items, self.bytes);
                self.items = 0;
                self.bytes = 0;
                self.opened_at_ms = None;
                out
            } else {
                BatchOut::Accumulate
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_batch_coalescer() {
    let mut b = BatchCoalescer { items: 0, bytes: 0, max_items: 3, max_bytes: 100, max_delay_ms: 20, opened_at_ms: None };
    assert_eq!(b.step(BatchIn::AddItem { bytes: 60, now_ms: 10 }), BatchOut::Accumulate);
    assert_eq!(b.step(BatchIn::AddItem { bytes: 50, now_ms: 15 }), BatchOut::Flush(1, 60));
    assert_eq!(b.items, 1);
    assert_eq!(b.step(BatchIn::Tick(35)), BatchOut::Flush(1, 50));
    assert_eq!(b.step(BatchIn::AddItem { bytes: 101, now_ms: 40 }), BatchOut::OversizeItem);
}",
    },
];
