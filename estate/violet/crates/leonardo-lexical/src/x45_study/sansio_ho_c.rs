//! Pure-Rust Sans-I/O tasks chunk C.
#![forbid(unsafe_code)]

use super::sansio_swe::{SansIoSplit, SansIoTask};

pub const HOLDOUT_SANSIO_C: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-ho-08",
        split: SansIoSplit::Holdout,
        mechanism: "flow_control_credit_window",
        struct_name: "MuxFlowController",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (flow-control credit window):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlowEvt { TrySend(u32), ConnGrant(u32), StreamGrant(u32) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlowAction { Emit(u32), Blocked, ErrorOverflow }
pub struct MuxFlowController { pub conn_avail: u32, pub stream_avail: u32, pub cap: u32 }
```
Implement `pub fn step(&mut self, ev: FlowEvt) -> FlowAction`:
- `TrySend(n)`: let `allowed = n.min(conn_avail).min(stream_avail)`; if `n > 0 && allowed == 0`, return `Blocked`; subtract `allowed` from both `conn_avail` and `stream_avail`, return `Emit(allowed)`.
- `ConnGrant(g)`: if `g == 0 || conn_avail.saturating_add(g) > cap`, return `ErrorOverflow`; else `conn_avail += g; Emit(0)`.
- `StreamGrant(g)`: if `g == 0 || stream_avail.saturating_add(g) > cap`, return `ErrorOverflow`; else `stream_avail += g; Emit(0)`.
Output ONLY `pub fn step(&mut self, ev: FlowEvt) -> FlowAction { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum FlowEvt { TrySend(u32), ConnGrant(u32), StreamGrant(u32) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum FlowAction { Emit(u32), Blocked, ErrorOverflow }
#[allow(dead_code)] pub struct MuxFlowController { pub conn_avail: u32, pub stream_avail: u32, pub cap: u32 }",
        gold_fn: "pub fn step(&mut self, ev: FlowEvt) -> FlowAction {
    match ev {
        FlowEvt::TrySend(n) => {
            let allowed = n.min(self.conn_avail).min(self.stream_avail);
            if n > 0 && allowed == 0 {
                FlowAction::Blocked
            } else {
                self.conn_avail -= allowed;
                self.stream_avail -= allowed;
                FlowAction::Emit(allowed)
            }
        }
        FlowEvt::ConnGrant(g) => {
            if g == 0 || self.conn_avail.saturating_add(g) > self.cap {
                FlowAction::ErrorOverflow
            } else {
                self.conn_avail += g;
                FlowAction::Emit(0)
            }
        }
        FlowEvt::StreamGrant(g) => {
            if g == 0 || self.stream_avail.saturating_add(g) > self.cap {
                FlowAction::ErrorOverflow
            } else {
                self.stream_avail += g;
                FlowAction::Emit(0)
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_ho_flow() {
    let mut fc = MuxFlowController { conn_avail: 50, stream_avail: 30, cap: 100 };
    assert_eq!(fc.step(FlowEvt::TrySend(40)), FlowAction::Emit(30));
    assert_eq!(fc.conn_avail, 20);
    assert_eq!(fc.step(FlowEvt::TrySend(10)), FlowAction::Blocked);
    assert_eq!(fc.step(FlowEvt::StreamGrant(0)), FlowAction::ErrorOverflow);
    assert_eq!(fc.step(FlowEvt::StreamGrant(101)), FlowAction::ErrorOverflow);
    assert_eq!(fc.step(FlowEvt::StreamGrant(40)), FlowAction::Emit(0));
    assert_eq!(fc.step(FlowEvt::TrySend(25)), FlowAction::Emit(20));
}",
    },
    SansIoTask {
        task_id: "sansio-ho-09",
        split: SansIoSplit::Holdout,
        mechanism: "idempotent_ack_dedup",
        struct_name: "IdempotencyRing",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (idempotent ack dedup):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DedupOut { Accepted, Duplicate, InvalidZero }
pub struct IdempotencyRing { pub keys: [u64; 4], pub cursor: usize }
```
Implement `pub fn step(&mut self, key: u64) -> DedupOut`:
- If `key == 0`, return `InvalidZero`.
- If `keys` already contains `key`, return `Duplicate`.
- Otherwise write `keys[cursor % 4] = key`, set `cursor = (cursor + 1) % 4`, return `Accepted`.
Output ONLY `pub fn step(&mut self, key: u64) -> DedupOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum DedupOut { Accepted, Duplicate, InvalidZero }
#[allow(dead_code)] pub struct IdempotencyRing { pub keys: [u64; 4], pub cursor: usize }",
        gold_fn: "pub fn step(&mut self, key: u64) -> DedupOut {
    if key == 0 {
        return DedupOut::InvalidZero;
    }
    if self.keys.contains(&key) {
        return DedupOut::Duplicate;
    }
    let slot = self.cursor % self.keys.len();
    self.keys[slot] = key;
    self.cursor = (slot + 1) % self.keys.len();
    DedupOut::Accepted
}",
        held_out_tests: "#[test] fn test_ho_dedup_ring() {
    let mut r = IdempotencyRing { keys: [0; 4], cursor: 0 };
    assert_eq!(r.step(0), DedupOut::InvalidZero);
    for k in 10..14 { assert_eq!(r.step(k), DedupOut::Accepted); }
    assert_eq!(r.step(11), DedupOut::Duplicate);
    assert_eq!(r.step(14), DedupOut::Accepted);
    assert_eq!(r.step(10), DedupOut::Accepted);
}",
    },
    SansIoTask {
        task_id: "sansio-ho-10",
        split: SansIoSplit::Holdout,
        mechanism: "keepalive_idle_timeout",
        struct_name: "HeartbeatWatchdog",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (keepalive idle timeout):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HbEvent { Poll(u64), FrameSeen(u64), PongSeen(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HbAction { Idle, EmitPing, Dead }
pub struct HeartbeatWatchdog { pub last_seen_ms: u64, pub next_probe_ms: Option<u64>, pub missed: u8, pub max_missed: u8, pub interval_ms: u64 }
```
Implement `pub fn step(&mut self, ev: HbEvent) -> HbAction`:
- `FrameSeen(t)` | `PongSeen(t)`: `last_seen_ms = last_seen_ms.max(t); next_probe_ms = None; missed = 0; Idle`.
- `Poll(t)`: if `missed >= max_missed` return `Dead`; match `next_probe_ms`:
  - `Some(deadline)` => if `t >= deadline` { `missed += 1; if missed >= max_missed { Dead } else { next_probe_ms = Some(t.saturating_add(interval_ms)); EmitPing }` } else `Idle`.
  - `None` => if `t.saturating_sub(last_seen_ms) >= interval_ms` { `next_probe_ms = Some(t.saturating_add(interval_ms)); EmitPing` } else `Idle`.
Output ONLY `pub fn step(&mut self, ev: HbEvent) -> HbAction { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum HbEvent { Poll(u64), FrameSeen(u64), PongSeen(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum HbAction { Idle, EmitPing, Dead }
#[allow(dead_code)] pub struct HeartbeatWatchdog { pub last_seen_ms: u64, pub next_probe_ms: Option<u64>, pub missed: u8, pub max_missed: u8, pub interval_ms: u64 }",
        gold_fn: "pub fn step(&mut self, ev: HbEvent) -> HbAction {
    match ev {
        HbEvent::FrameSeen(t) | HbEvent::PongSeen(t) => {
            self.last_seen_ms = self.last_seen_ms.max(t);
            self.next_probe_ms = None;
            self.missed = 0;
            HbAction::Idle
        }
        HbEvent::Poll(t) => {
            if self.missed >= self.max_missed {
                return HbAction::Dead;
            }
            if let Some(deadline) = self.next_probe_ms {
                if t >= deadline {
                    self.missed += 1;
                    if self.missed >= self.max_missed {
                        HbAction::Dead
                    } else {
                        self.next_probe_ms = Some(t.saturating_add(self.interval_ms));
                        HbAction::EmitPing
                    }
                } else {
                    HbAction::Idle
                }
            } else if t.saturating_sub(self.last_seen_ms) >= self.interval_ms {
                self.next_probe_ms = Some(t.saturating_add(self.interval_ms));
                HbAction::EmitPing
            } else {
                HbAction::Idle
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_ho_watchdog() {
    let mut w = HeartbeatWatchdog { last_seen_ms: 0, next_probe_ms: None, missed: 0, max_missed: 2, interval_ms: 100 };
    assert_eq!(w.step(HbEvent::Poll(99)), HbAction::Idle);
    assert_eq!(w.step(HbEvent::Poll(100)), HbAction::EmitPing);
    assert_eq!(w.step(HbEvent::Poll(200)), HbAction::EmitPing);
    assert_eq!(w.missed, 1);
    assert_eq!(w.step(HbEvent::PongSeen(250)), HbAction::Idle);
    assert_eq!(w.missed, 0);
    assert_eq!(w.step(HbEvent::Poll(350)), HbAction::EmitPing);
    assert_eq!(w.step(HbEvent::Poll(450)), HbAction::EmitPing);
    assert_eq!(w.step(HbEvent::Poll(550)), HbAction::Dead);
}",
    },
    SansIoTask {
        task_id: "sansio-ho-11",
        split: SansIoSplit::Holdout,
        mechanism: "graceful_half_close_drain",
        struct_name: "DuplexShutdown",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (graceful half-close drain):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShutdownCmd { Send(usize), Sent(usize), CloseTx, RxEof, Reset }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShutdownOut { Mode(ShutdownMode), RejectedAfterClose, Aborted }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShutdownMode { Active, LocalDraining, RemoteEnded, Closed, Aborted }
pub struct DuplexShutdown { pub tx_closed: bool, pub rx_eof: bool, pub tx_buf: usize, pub aborted: bool }
```
Implement `pub fn step(&mut self, cmd: ShutdownCmd) -> ShutdownOut`:
- `Reset` or if `aborted`: `aborted = true; Aborted`.
- `Send(n)`: if `tx_closed` return `RejectedAfterClose`; `tx_buf = tx_buf.saturating_add(n)`.
- `Sent(n)`: `tx_buf = tx_buf.saturating_sub(n)`. `CloseTx`: `tx_closed = true`. `RxEof`: `rx_eof = true`.
- Otherwise return `Mode(m)` where `m` is `Closed` if `tx_closed && rx_eof && tx_buf == 0`, else `LocalDraining` if `tx_closed`, else `RemoteEnded` if `rx_eof`, else `Active`.
Output ONLY `pub fn step(&mut self, cmd: ShutdownCmd) -> ShutdownOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ShutdownCmd { Send(usize), Sent(usize), CloseTx, RxEof, Reset }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ShutdownOut { Mode(ShutdownMode), RejectedAfterClose, Aborted }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ShutdownMode { Active, LocalDraining, RemoteEnded, Closed, Aborted }
#[allow(dead_code)] pub struct DuplexShutdown { pub tx_closed: bool, pub rx_eof: bool, pub tx_buf: usize, pub aborted: bool }",
        gold_fn: "pub fn step(&mut self, cmd: ShutdownCmd) -> ShutdownOut {
    if self.aborted || matches!(cmd, ShutdownCmd::Reset) {
        self.aborted = true;
        return ShutdownOut::Aborted;
    }
    match cmd {
        ShutdownCmd::Send(n) => {
            if self.tx_closed {
                return ShutdownOut::RejectedAfterClose;
            }
            self.tx_buf = self.tx_buf.saturating_add(n);
        }
        ShutdownCmd::Sent(n) => self.tx_buf = self.tx_buf.saturating_sub(n),
        ShutdownCmd::CloseTx => self.tx_closed = true,
        ShutdownCmd::RxEof => self.rx_eof = true,
        ShutdownCmd::Reset => {}
    }
    let m = if self.tx_closed && self.rx_eof && self.tx_buf == 0 {
        ShutdownMode::Closed
    } else if self.tx_closed {
        ShutdownMode::LocalDraining
    } else if self.rx_eof {
        ShutdownMode::RemoteEnded
    } else {
        ShutdownMode::Active
    };
    ShutdownOut::Mode(m)
}",
        held_out_tests: "#[test] fn test_ho_shutdown() {
    let mut d = DuplexShutdown { tx_closed: false, rx_eof: false, tx_buf: 0, aborted: false };
    assert_eq!(d.step(ShutdownCmd::Send(20)), ShutdownOut::Mode(ShutdownMode::Active));
    assert_eq!(d.step(ShutdownCmd::CloseTx), ShutdownOut::Mode(ShutdownMode::LocalDraining));
    assert_eq!(d.step(ShutdownCmd::Send(1)), ShutdownOut::RejectedAfterClose);
    assert_eq!(d.step(ShutdownCmd::RxEof), ShutdownOut::Mode(ShutdownMode::LocalDraining));
    assert_eq!(d.step(ShutdownCmd::Sent(20)), ShutdownOut::Mode(ShutdownMode::Closed));
    assert_eq!(d.step(ShutdownCmd::Reset), ShutdownOut::Aborted);
    assert_eq!(d.step(ShutdownCmd::Sent(1)), ShutdownOut::Aborted);
}",
    },
];
