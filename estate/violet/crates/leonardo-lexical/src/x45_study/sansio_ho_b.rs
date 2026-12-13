//! Pure-Rust Sans-I/O tasks chunk B.
#![forbid(unsafe_code)]

use super::sansio_swe::{SansIoSplit, SansIoTask};

pub const HOLDOUT_SANSIO_B: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-ho-04",
        split: SansIoSplit::Holdout,
        mechanism: "tls_handshake_readiness",
        struct_name: "SessionTransport",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (TLS handshake readiness):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HandshakeState { Idle, Negotiating, Established, Terminated }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TlsEvent { Start, PeerCert(bool), Complete, Close, WriteApp(usize) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TlsAction { WaitPeer, Established, Forward(usize), Blocked, Closed }
pub struct SessionTransport { pub state: HandshakeState, pub peer_verified: bool }
```
Implement `pub fn step(&mut self, ev: TlsEvent) -> TlsAction`:
- `Close`: `state = Terminated; Closed`. If `state == Terminated`: return `Closed`.
- `Start`: if `state == Idle` { `state = Negotiating; WaitPeer` } else `Blocked`.
- `PeerCert(ok)`: if `state == Negotiating && ok` { `peer_verified = true; WaitPeer` } else { `state = Terminated; Closed` }.
- `Complete`: if `state == Negotiating && peer_verified` { `state = Established; Established` } else { `state = Terminated; Closed` }.
- `WriteApp(n)`: if `state == Established && peer_verified` { `Forward(n)` } else { `Blocked` }.
Output ONLY `pub fn step(&mut self, ev: TlsEvent) -> TlsAction { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum HandshakeState { Idle, Negotiating, Established, Terminated }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum TlsEvent { Start, PeerCert(bool), Complete, Close, WriteApp(usize) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum TlsAction { WaitPeer, Established, Forward(usize), Blocked, Closed }
#[allow(dead_code)] pub struct SessionTransport { pub state: HandshakeState, pub peer_verified: bool }",
        gold_fn: "pub fn step(&mut self, ev: TlsEvent) -> TlsAction {
    if matches!(ev, TlsEvent::Close) || self.state == HandshakeState::Terminated {
        self.state = HandshakeState::Terminated;
        return TlsAction::Closed;
    }
    match ev {
        TlsEvent::Start => {
            if self.state == HandshakeState::Idle {
                self.state = HandshakeState::Negotiating;
                TlsAction::WaitPeer
            } else {
                TlsAction::Blocked
            }
        }
        TlsEvent::PeerCert(ok) => {
            if self.state == HandshakeState::Negotiating && ok {
                self.peer_verified = true;
                TlsAction::WaitPeer
            } else {
                self.state = HandshakeState::Terminated;
                TlsAction::Closed
            }
        }
        TlsEvent::Complete => {
            if self.state == HandshakeState::Negotiating && self.peer_verified {
                self.state = HandshakeState::Established;
                TlsAction::Established
            } else {
                self.state = HandshakeState::Terminated;
                TlsAction::Closed
            }
        }
        TlsEvent::WriteApp(n) => {
            if self.state == HandshakeState::Established && self.peer_verified {
                TlsAction::Forward(n)
            } else {
                TlsAction::Blocked
            }
        }
        TlsEvent::Close => TlsAction::Closed,
    }
}",
        held_out_tests: "#[test] fn test_ho_tls() {
    let mut s = SessionTransport { state: HandshakeState::Idle, peer_verified: false };
    assert_eq!(s.step(TlsEvent::WriteApp(10)), TlsAction::Blocked);
    assert_eq!(s.step(TlsEvent::Start), TlsAction::WaitPeer);
    assert_eq!(s.step(TlsEvent::Complete), TlsAction::Closed);
    let mut s2 = SessionTransport { state: HandshakeState::Idle, peer_verified: false };
    assert_eq!(s2.step(TlsEvent::Start), TlsAction::WaitPeer);
    assert_eq!(s2.step(TlsEvent::PeerCert(true)), TlsAction::WaitPeer);
    assert_eq!(s2.step(TlsEvent::Complete), TlsAction::Established);
    assert_eq!(s2.step(TlsEvent::WriteApp(64)), TlsAction::Forward(64));
    assert_eq!(s2.step(TlsEvent::Close), TlsAction::Closed);
}",
    },
    SansIoTask {
        task_id: "sansio-ho-05",
        split: SansIoSplit::Holdout,
        mechanism: "token_bucket_burst_refill",
        struct_name: "RateLimiter",
        fn_name: "allow",
        user_prompt: "Pure-Rust Sans-I/O task (token bucket burst/refill):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuotaResult { Permitted { remaining_milli: u64 }, Throttled { deficit_milli: u64 } }
pub struct RateLimiter { pub milli_tokens: u64, pub max_milli: u64, pub rate_per_ms: u64, pub prev_ms: u64 }
```
Implement `pub fn allow(&mut self, now_ms: u64, need_milli: u64) -> QuotaResult`:
- If `now_ms > prev_ms`: `milli_tokens = milli_tokens.saturating_add((now_ms - prev_ms).saturating_mul(rate_per_ms)).min(max_milli)` and `prev_ms = now_ms`.
- If `milli_tokens >= need_milli`: `milli_tokens -= need_milli; Permitted { remaining_milli: milli_tokens }`.
- Else: `Throttled { deficit_milli: need_milli - milli_tokens }`.
Output ONLY `pub fn allow(&mut self, now_ms: u64, need_milli: u64) -> QuotaResult { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum QuotaResult { Permitted { remaining_milli: u64 }, Throttled { deficit_milli: u64 } }
#[allow(dead_code)] pub struct RateLimiter { pub milli_tokens: u64, pub max_milli: u64, pub rate_per_ms: u64, pub prev_ms: u64 }",
        gold_fn: "pub fn allow(&mut self, now_ms: u64, need_milli: u64) -> QuotaResult {
    if now_ms > self.prev_ms {
        let add = (now_ms - self.prev_ms).saturating_mul(self.rate_per_ms);
        self.milli_tokens = self.milli_tokens.saturating_add(add).min(self.max_milli);
        self.prev_ms = now_ms;
    }
    if self.milli_tokens >= need_milli {
        self.milli_tokens -= need_milli;
        QuotaResult::Permitted { remaining_milli: self.milli_tokens }
    } else {
        QuotaResult::Throttled { deficit_milli: need_milli - self.milli_tokens }
    }
}",
        held_out_tests: "#[test] fn test_ho_rate_limiter() {
    let mut r = RateLimiter { milli_tokens: 100, max_milli: 500, rate_per_ms: 50, prev_ms: 10 };
    assert_eq!(r.allow(12, 150), QuotaResult::Permitted { remaining_milli: 50 });
    assert_eq!(r.allow(12, 120), QuotaResult::Throttled { deficit_milli: 70 });
    assert_eq!(r.allow(5, 60), QuotaResult::Throttled { deficit_milli: 10 });
    assert_eq!(r.allow(100, 500), QuotaResult::Permitted { remaining_milli: 0 });
}",
    },
    SansIoTask {
        task_id: "sansio-ho-06",
        split: SansIoSplit::Holdout,
        mechanism: "circuit_breaker_half_open",
        struct_name: "FaultBreaker",
        fn_name: "allow",
        user_prompt: "Pure-Rust Sans-I/O task (circuit breaker half-open recovery):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TriState { Healthy, Tripped, Probing }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FaultOp { Acquire(u64), ReportOk, ReportErr(u64) }
pub struct FaultBreaker { pub mode: TriState, pub errors: u16, pub max_errors: u16, pub probe_in_flight: bool, pub reopen_tick: u64 }
```
Implement `pub fn allow(&mut self, op: FaultOp, wait_ticks: u64) -> bool`:
- `Acquire(now)`: `Healthy`->`true`; `Probing`-> if `!probe_in_flight` { `probe_in_flight = true; true` } else `false`; `Tripped`-> if `now >= reopen_tick` { `mode = Probing; probe_in_flight = true; true` } else `false`.
- `ReportOk`: `errors = 0; probe_in_flight = false; if mode == Probing { mode = Healthy; } true`.
- `ReportErr(now)`: `probe_in_flight = false`; if `mode == Probing` { `mode = Tripped; reopen_tick = now.saturating_add(wait_ticks)` } else if `mode == Healthy` { `errors += 1; if errors >= max_errors { mode = Tripped; reopen_tick = now.saturating_add(wait_ticks); }` }; `false`.
Output ONLY `pub fn allow(&mut self, op: FaultOp, wait_ticks: u64) -> bool { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum TriState { Healthy, Tripped, Probing }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum FaultOp { Acquire(u64), ReportOk, ReportErr(u64) }
#[allow(dead_code)] pub struct FaultBreaker { pub mode: TriState, pub errors: u16, pub max_errors: u16, pub probe_in_flight: bool, pub reopen_tick: u64 }",
        gold_fn: "pub fn allow(&mut self, op: FaultOp, wait_ticks: u64) -> bool {
    match op {
        FaultOp::Acquire(now) => match self.mode {
            TriState::Healthy => true,
            TriState::Probing => {
                if !self.probe_in_flight {
                    self.probe_in_flight = true;
                    true
                } else {
                    false
                }
            }
            TriState::Tripped => {
                if now >= self.reopen_tick {
                    self.mode = TriState::Probing;
                    self.probe_in_flight = true;
                    true
                } else {
                    false
                }
            }
        },
        FaultOp::ReportOk => {
            self.errors = 0;
            self.probe_in_flight = false;
            if self.mode == TriState::Probing {
                self.mode = TriState::Healthy;
            }
            true
        }
        FaultOp::ReportErr(now) => {
            self.probe_in_flight = false;
            match self.mode {
                TriState::Probing => {
                    self.mode = TriState::Tripped;
                    self.reopen_tick = now.saturating_add(wait_ticks);
                }
                TriState::Healthy => {
                    self.errors += 1;
                    if self.errors >= self.max_errors {
                        self.mode = TriState::Tripped;
                        self.reopen_tick = now.saturating_add(wait_ticks);
                    }
                }
                TriState::Tripped => {}
            }
            false
        }
    }
}",
        held_out_tests: "#[test] fn test_ho_fault_breaker() {
    let mut fb = FaultBreaker { mode: TriState::Healthy, errors: 0, max_errors: 2, probe_in_flight: false, reopen_tick: 0 };
    assert!(!fb.allow(FaultOp::ReportErr(5), 20));
    assert!(!fb.allow(FaultOp::ReportErr(10), 20));
    assert_eq!(fb.mode, TriState::Tripped);
    assert!(!fb.allow(FaultOp::Acquire(29), 20));
    assert!(fb.allow(FaultOp::Acquire(30), 20));
    assert!(!fb.allow(FaultOp::Acquire(31), 20));
    assert!(!fb.allow(FaultOp::ReportErr(32), 20));
    assert_eq!(fb.mode, TriState::Tripped);
    assert!(fb.allow(FaultOp::Acquire(52), 20));
    assert!(fb.allow(FaultOp::ReportOk, 20));
    assert_eq!(fb.mode, TriState::Healthy);
}",
    },
    SansIoTask {
        task_id: "sansio-ho-07",
        split: SansIoSplit::Holdout,
        mechanism: "sequence_reorder_window",
        struct_name: "SlidingRxBuffer",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (sequence reorder window):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RxOutcome { CumulativeAck { ack: u32, count: u32 }, Queued, StaleOrDup, RejectedWindow }
pub struct SlidingRxBuffer { pub base_seq: u32, pub seen_mask: u32, pub win: u32 }
```
Implement `pub fn step(&mut self, seq: u32) -> RxOutcome`:
- If `seq < base_seq`, return `StaleOrDup`. Let `off = seq - base_seq`; if `off >= win || off >= 32`, return `RejectedWindow`.
- If `off == 0`: `base_seq += 1; let mut c = 1; while (seen_mask & 1) == 1 { seen_mask >>= 1; base_seq += 1; c += 1; } seen_mask >>= 1; return CumulativeAck { ack: base_seq, count: c }`.
- Else: `b = 1u32 << (off - 1)`; if `(seen_mask & b) != 0` return `StaleOrDup`; `seen_mask |= b`; return `Queued`.
Output ONLY `pub fn step(&mut self, seq: u32) -> RxOutcome { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum RxOutcome { CumulativeAck { ack: u32, count: u32 }, Queued, StaleOrDup, RejectedWindow }
#[allow(dead_code)] pub struct SlidingRxBuffer { pub base_seq: u32, pub seen_mask: u32, pub win: u32 }",
        gold_fn: "pub fn step(&mut self, seq: u32) -> RxOutcome {
    if seq < self.base_seq {
        return RxOutcome::StaleOrDup;
    }
    let off = seq - self.base_seq;
    if off >= self.win || off >= 32 {
        return RxOutcome::RejectedWindow;
    }
    if off == 0 {
        self.base_seq += 1;
        let mut count = 1u32;
        while (self.seen_mask & 1) == 1 {
            self.seen_mask >>= 1;
            self.base_seq += 1;
            count += 1;
        }
        self.seen_mask >>= 1;
        RxOutcome::CumulativeAck { ack: self.base_seq, count }
    } else {
        let b = 1u32 << (off - 1);
        if (self.seen_mask & b) != 0 {
            RxOutcome::StaleOrDup
        } else {
            self.seen_mask |= b;
            RxOutcome::Queued
        }
    }
}",
        held_out_tests: "#[test] fn test_ho_reorder() {
    let mut rx = SlidingRxBuffer { base_seq: 1, seen_mask: 0, win: 4 };
    assert_eq!(rx.step(3), RxOutcome::Queued);
    assert_eq!(rx.step(2), RxOutcome::Queued);
    assert_eq!(rx.step(5), RxOutcome::RejectedWindow);
    assert_eq!(rx.step(1), RxOutcome::CumulativeAck { ack: 4, count: 3 });
    assert_eq!(rx.step(2), RxOutcome::StaleOrDup);
    assert_eq!(rx.step(4), RxOutcome::CumulativeAck { ack: 5, count: 1 });
}",
    },
];
