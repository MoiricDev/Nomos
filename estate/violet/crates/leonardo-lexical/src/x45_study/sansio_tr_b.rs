//! Pure-Rust Sans-I/O tasks chunk B.
#![forbid(unsafe_code)]

use super::sansio_swe::{SansIoSplit, SansIoTask};

pub const TRAIN_SANSIO_B: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-tr-04",
        split: SansIoSplit::Train,
        mechanism: "tls_handshake_readiness",
        struct_name: "TlsGate",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (TLS handshake readiness):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TlsPhase { Init, ClientHelloSent, HandshakeDone, AlertClosed }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TlsInput { SentHello, RecvServerFinished { alpn_valid: bool }, FatalAlert, SendAppData }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TlsOutput { ContinueHandshake, ReadyForAppData, SendProtected, RejectNotReady }
pub struct TlsGate { pub phase: TlsPhase, pub alpn_ok: bool }
```
Implement `pub fn step(&mut self, ev: TlsInput) -> TlsOutput`:
- `FatalAlert`: set `phase = AlertClosed`, return `RejectNotReady`.
- If `phase == AlertClosed`: return `RejectNotReady`.
- `SentHello`: if `phase == Init` { `phase = ClientHelloSent; ContinueHandshake` } else { `RejectNotReady` }.
- `RecvServerFinished { alpn_valid }`: if `phase == ClientHelloSent && alpn_valid` { `phase = HandshakeDone; alpn_ok = true; ReadyForAppData` } else { `phase = AlertClosed; RejectNotReady` }.
- `SendAppData`: if `phase == HandshakeDone && alpn_ok` { `SendProtected` } else { `RejectNotReady` }.
Output ONLY `pub fn step(&mut self, ev: TlsInput) -> TlsOutput { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum TlsPhase { Init, ClientHelloSent, HandshakeDone, AlertClosed }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum TlsInput { SentHello, RecvServerFinished { alpn_valid: bool }, FatalAlert, SendAppData }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum TlsOutput { ContinueHandshake, ReadyForAppData, SendProtected, RejectNotReady }
#[allow(dead_code)] pub struct TlsGate { pub phase: TlsPhase, pub alpn_ok: bool }",
        gold_fn: "pub fn step(&mut self, ev: TlsInput) -> TlsOutput {
  if matches!(ev, TlsInput::FatalAlert) || self.phase == TlsPhase::AlertClosed {
    self.phase = TlsPhase::AlertClosed;
    return TlsOutput::RejectNotReady;
  }
  match ev {
    TlsInput::SentHello if self.phase == TlsPhase::Init => {
      self.phase = TlsPhase::ClientHelloSent;
      TlsOutput::ContinueHandshake
    }
    TlsInput::RecvServerFinished { alpn_valid } if self.phase == TlsPhase::ClientHelloSent && alpn_valid => {
      self.phase = TlsPhase::HandshakeDone;
      self.alpn_ok = true;
      TlsOutput::ReadyForAppData
    }
    TlsInput::RecvServerFinished { .. } => { self.phase = TlsPhase::AlertClosed; TlsOutput::RejectNotReady }
    TlsInput::SendAppData if self.phase == TlsPhase::HandshakeDone && self.alpn_ok => TlsOutput::SendProtected,
    _ => TlsOutput::RejectNotReady,
  }
}",
        held_out_tests: "#[test] fn test_tls_gate() {
    let mut g = TlsGate { phase: TlsPhase::Init, alpn_ok: false };
    assert_eq!(g.step(TlsInput::SendAppData), TlsOutput::RejectNotReady);
    assert_eq!(g.step(TlsInput::SentHello), TlsOutput::ContinueHandshake);
    assert_eq!(g.step(TlsInput::SendAppData), TlsOutput::RejectNotReady);
    assert_eq!(g.step(TlsInput::RecvServerFinished { alpn_valid: true }), TlsOutput::ReadyForAppData);
    assert_eq!(g.step(TlsInput::SendAppData), TlsOutput::SendProtected);
    assert_eq!(g.step(TlsInput::FatalAlert), TlsOutput::RejectNotReady);
    assert_eq!(g.step(TlsInput::SendAppData), TlsOutput::RejectNotReady);
}",
    },
    SansIoTask {
        task_id: "sansio-tr-05",
        split: SansIoSplit::Train,
        mechanism: "token_bucket_burst_refill",
        struct_name: "TokenBucket",
        fn_name: "allow",
        user_prompt: "Pure-Rust Sans-I/O task (token bucket burst/refill):
```rust
pub struct TokenBucket { pub tokens: u64, pub burst: u64, pub refill_per_tick: u64, pub last_tick: u64 }
```
Implement `pub fn allow(&mut self, now_tick: u64, cost: u64) -> bool`:
- If `now_tick > last_tick`, compute `elapsed = now_tick - last_tick`, add `elapsed.saturating_mul(refill_per_tick)` to `tokens` clamped to `burst` (`min(burst)`), and set `last_tick = now_tick`.
- If `tokens >= cost`, subtract `cost` from `tokens` and return `true`; else return `false`.
Doc tests: `tokens=2,burst=5,refill_per_tick=2,last_tick=0`: `allow(1,3)`->`true` (`tokens==1`), `allow(1,2)`->`false`, `allow(10,5)`->`true` (`tokens==0`).
Output ONLY `pub fn allow(&mut self, now_tick: u64, cost: u64) -> bool { ... }`.",
        harness_preamble: "#[allow(dead_code)] pub struct TokenBucket { pub tokens: u64, pub burst: u64, pub refill_per_tick: u64, pub last_tick: u64 }",
        gold_fn: "pub fn allow(&mut self, now_tick: u64, cost: u64) -> bool {
    if now_tick > self.last_tick {
        let add = (now_tick - self.last_tick).saturating_mul(self.refill_per_tick);
        self.tokens = self.tokens.saturating_add(add).min(self.burst);
        self.last_tick = now_tick;
    }
    if self.tokens >= cost {
        self.tokens -= cost;
        true
    } else {
        false
    }
}",
        held_out_tests: "#[test] fn test_token_bucket() {
    let mut b = TokenBucket { tokens: 2, burst: 5, refill_per_tick: 2, last_tick: 10 };
    assert!(b.allow(11, 3));
    assert_eq!(b.tokens, 1);
    assert!(!b.allow(11, 2));
    assert!(!b.allow(5, 2));
    assert_eq!(b.last_tick, 11);
    assert!(b.allow(20, 5));
    assert_eq!(b.tokens, 0);
}",
    },
    SansIoTask {
        task_id: "sansio-tr-06",
        split: SansIoSplit::Train,
        mechanism: "circuit_breaker_half_open",
        struct_name: "CircuitBreaker",
        fn_name: "allow",
        user_prompt: "Pure-Rust Sans-I/O task (circuit breaker half-open recovery):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BreakerState { Closed, Open, HalfOpen }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BreakerEvt { Check(u64), Success, Failure(u64) }
pub struct CircuitBreaker { pub state: BreakerState, pub consec_fail: u32, pub trip_at: u32, pub probe_ok: u32, pub recover_need: u32, pub open_until_ms: u64 }
```
Implement `pub fn allow(&mut self, evt: BreakerEvt, cooldown_ms: u64) -> bool`:
- `Check(now)`: `Closed`->`true`; `HalfOpen`->`true`; `Open`-> if `now >= open_until_ms` { `state = HalfOpen; probe_ok = 0; true` } else `false`.
- `Success`: `consec_fail = 0`; if `state == HalfOpen` { `probe_ok += 1; if probe_ok >= recover_need { state = Closed; probe_ok = 0; }` }; return `true`.
- `Failure(now)`: `probe_ok = 0`; if `state == HalfOpen` { `state = Open; open_until_ms = now.saturating_add(cooldown_ms)` } else if `state == Closed` { `consec_fail += 1; if consec_fail >= trip_at { state = Open; open_until_ms = now.saturating_add(cooldown_ms); }` }; return `false`.
Output ONLY `pub fn allow(&mut self, evt: BreakerEvt, cooldown_ms: u64) -> bool { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum BreakerState { Closed, Open, HalfOpen }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum BreakerEvt { Check(u64), Success, Failure(u64) }
#[allow(dead_code)] pub struct CircuitBreaker { pub state: BreakerState, pub consec_fail: u32, pub trip_at: u32, pub probe_ok: u32, pub recover_need: u32, pub open_until_ms: u64 }",
        gold_fn: "pub fn allow(&mut self, evt: BreakerEvt, cooldown_ms: u64) -> bool {
  match evt {
    BreakerEvt::Check(now) => match self.state {
      BreakerState::Closed | BreakerState::HalfOpen => true,
      BreakerState::Open if now >= self.open_until_ms => {
        self.state = BreakerState::HalfOpen;
        self.probe_ok = 0;
        true
      }
      BreakerState::Open => false,
    },
    BreakerEvt::Success => {
      self.consec_fail = 0;
      if self.state == BreakerState::HalfOpen {
        self.probe_ok += 1;
        if self.probe_ok >= self.recover_need { self.state = BreakerState::Closed; self.probe_ok = 0; }
      }
      true
    }
    BreakerEvt::Failure(now) => {
      self.probe_ok = 0;
      if self.state == BreakerState::HalfOpen {
        self.state = BreakerState::Open;
        self.open_until_ms = now.saturating_add(cooldown_ms);
      } else if self.state == BreakerState::Closed {
        self.consec_fail += 1;
        if self.consec_fail >= self.trip_at {
          self.state = BreakerState::Open;
          self.open_until_ms = now.saturating_add(cooldown_ms);
        }
      }
      false
    }
  }
}",
        held_out_tests: "#[test] fn test_circuit_breaker() {
    let mut cb = CircuitBreaker { state: BreakerState::Closed, consec_fail: 0, trip_at: 2, probe_ok: 0, recover_need: 2, open_until_ms: 0 };
    assert!(!cb.allow(BreakerEvt::Failure(10), 50));
    assert_eq!(cb.state, BreakerState::Closed);
    assert!(!cb.allow(BreakerEvt::Failure(20), 50));
    assert_eq!(cb.state, BreakerState::Open);
    assert!(!cb.allow(BreakerEvt::Check(69), 50));
    assert!(cb.allow(BreakerEvt::Check(70), 50));
    assert_eq!(cb.state, BreakerState::HalfOpen);
    assert!(cb.allow(BreakerEvt::Success, 50));
    assert_eq!(cb.state, BreakerState::HalfOpen);
    assert!(!cb.allow(BreakerEvt::Failure(80), 50));
    assert_eq!(cb.state, BreakerState::Open);
    assert!(cb.allow(BreakerEvt::Check(130), 50));
    assert!(cb.allow(BreakerEvt::Success, 50));
    assert!(cb.allow(BreakerEvt::Success, 50));
    assert_eq!(cb.state, BreakerState::Closed);
}",
    },
    SansIoTask {
        task_id: "sansio-tr-07",
        split: SansIoSplit::Train,
        mechanism: "sequence_reorder_window",
        struct_name: "ReorderWindow",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (sequence reorder window):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SeqResult { DeliverBatch(u64), Buffered, DuplicateOrOld, OutOfWindow }
pub struct ReorderWindow { pub next_expected: u64, pub window: u64, pub buffered_mask: u64 }
```
Implement `pub fn step(&mut self, seq: u64) -> SeqResult`:
- If `seq < next_expected`, return `DuplicateOrOld`. Let `off = seq - next_expected`; if `off >= window || off >= 64`, return `OutOfWindow`.
- If `off == 0`: `next_expected += 1; let mut n = 1; while (buffered_mask & 1) == 1 { buffered_mask >>= 1; next_expected += 1; n += 1; } buffered_mask >>= 1; return DeliverBatch(n)`.
- Else: `bit = 1u64 << (off - 1)`; if `(buffered_mask & bit) != 0` return `DuplicateOrOld`; set `buffered_mask |= bit`, return `Buffered`.
Output ONLY `pub fn step(&mut self, seq: u64) -> SeqResult { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum SeqResult { DeliverBatch(u64), Buffered, DuplicateOrOld, OutOfWindow }
#[allow(dead_code)] pub struct ReorderWindow { pub next_expected: u64, pub window: u64, pub buffered_mask: u64 }",
        gold_fn: "pub fn step(&mut self, seq: u64) -> SeqResult {
    if seq < self.next_expected {
        return SeqResult::DuplicateOrOld;
    }
    let off = seq - self.next_expected;
    if off >= self.window || off >= 64 {
        return SeqResult::OutOfWindow;
    }
    if off == 0 {
        self.next_expected += 1;
        let mut n = 1u64;
        while (self.buffered_mask & 1) == 1 {
            self.buffered_mask >>= 1;
            self.next_expected += 1;
            n += 1;
        }
        self.buffered_mask >>= 1;
        SeqResult::DeliverBatch(n)
    } else {
        let bit = 1u64 << (off - 1);
        if (self.buffered_mask & bit) != 0 {
            SeqResult::DuplicateOrOld
        } else {
            self.buffered_mask |= bit;
            SeqResult::Buffered
        }
    }
}",
        held_out_tests: "#[test] fn test_reorder_window() {
    let mut r = ReorderWindow { next_expected: 10, window: 8, buffered_mask: 0 };
    assert_eq!(r.step(11), SeqResult::Buffered);
    assert_eq!(r.step(13), SeqResult::Buffered);
    assert_eq!(r.step(11), SeqResult::DuplicateOrOld);
    assert_eq!(r.step(18), SeqResult::OutOfWindow);
    assert_eq!(r.step(10), SeqResult::DeliverBatch(2));
    assert_eq!(r.next_expected, 12);
    assert_eq!(r.step(13), SeqResult::DuplicateOrOld);
    assert_eq!(r.step(12), SeqResult::DeliverBatch(2));
    assert_eq!(r.next_expected, 14);
    assert_eq!(r.step(9), SeqResult::DuplicateOrOld);
}",
    },
];
