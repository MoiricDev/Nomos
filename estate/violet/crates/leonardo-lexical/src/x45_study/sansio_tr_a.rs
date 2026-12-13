//! Pure-Rust Sans-I/O tasks chunk A.
#![forbid(unsafe_code)]

use super::sansio_swe::{SansIoSplit, SansIoTask};

pub const TRAIN_SANSIO_A: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-tr-00",
        split: SansIoSplit::Train,
        mechanism: "framing_backpressure",
        struct_name: "FrameQueue",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (framing backpressure):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueEvent { Enqueue(usize), Flushed(usize) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueAction { Accept, PauseProducer, ResumeProducer, RejectOverflow }
pub struct FrameQueue { pub buffered: usize, pub high_water: usize, pub low_water: usize, pub paused: bool }
```
Implement `pub fn step(&mut self, ev: QueueEvent) -> QueueAction`:
- On `Enqueue(n)`: if `buffered.saturating_add(n) > high_water`, set `paused = true` and return `RejectOverflow` (do not add `n`). Otherwise add `n` to `buffered`; if `!paused && buffered == high_water`, set `paused = true` and return `PauseProducer`; else return `Accept`.
- On `Flushed(n)`: `buffered = buffered.saturating_sub(n)`; if `paused && buffered <= low_water`, set `paused = false` and return `ResumeProducer`; else return `Accept`.
Doc tests:
- `FrameQueue{buffered:8,high_water:10,low_water:4,paused:false}.step(Enqueue(2))` -> `PauseProducer` (`buffered==10, paused==true`)
- `step(Enqueue(1))` -> `RejectOverflow` (`buffered==10`)
- `step(Flushed(6))` -> `ResumeProducer` (`buffered==4, paused==false`)
Output ONLY `pub fn step(&mut self, ev: QueueEvent) -> QueueAction { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum QueueEvent { Enqueue(usize), Flushed(usize) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum QueueAction { Accept, PauseProducer, ResumeProducer, RejectOverflow }
#[allow(dead_code)] pub struct FrameQueue { pub buffered: usize, pub high_water: usize, pub low_water: usize, pub paused: bool }",
        gold_fn: "pub fn step(&mut self, ev: QueueEvent) -> QueueAction {
    match ev {
        QueueEvent::Enqueue(n) => {
            if self.buffered.saturating_add(n) > self.high_water {
                self.paused = true;
                QueueAction::RejectOverflow
            } else {
                self.buffered += n;
                if !self.paused && self.buffered == self.high_water {
                    self.paused = true;
                    QueueAction::PauseProducer
                } else {
                    QueueAction::Accept
                }
            }
        }
        QueueEvent::Flushed(n) => {
            self.buffered = self.buffered.saturating_sub(n);
            if self.paused && self.buffered <= self.low_water {
                self.paused = false;
                QueueAction::ResumeProducer
            } else {
                QueueAction::Accept
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_backpressure() {
    let mut q = FrameQueue { buffered: 0, high_water: 10, low_water: 4, paused: false };
    assert_eq!(q.step(QueueEvent::Enqueue(5)), QueueAction::Accept);
    assert_eq!(q.step(QueueEvent::Enqueue(5)), QueueAction::PauseProducer);
    assert!(q.paused && q.buffered == 10);
    assert_eq!(q.step(QueueEvent::Enqueue(1)), QueueAction::RejectOverflow);
    assert_eq!(q.step(QueueEvent::Flushed(5)), QueueAction::Accept);
    assert!(q.paused && q.buffered == 5);
    assert_eq!(q.step(QueueEvent::Flushed(1)), QueueAction::ResumeProducer);
    assert!(!q.paused && q.buffered == 4);
    assert_eq!(q.step(QueueEvent::Flushed(100)), QueueAction::Accept);
    assert_eq!(q.buffered, 0);
}",
    },
    SansIoTask {
        task_id: "sansio-tr-01",
        split: SansIoSplit::Train,
        mechanism: "eof_drain",
        struct_name: "DecoderDrain",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (EOF drain):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeCmd { Feed(usize), Eof, PopFrame(usize) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeStep { NeedMore, Emit(usize), DrainedEof, ClosedErr }
pub struct DecoderDrain { pub buf_len: usize, pub eof_seen: bool, pub closed: bool }
```
Implement `pub fn step(&mut self, cmd: DecodeCmd) -> DecodeStep`:
- If `closed`, always return `ClosedErr`.
- `Feed(n)`: if `eof_seen` return `ClosedErr`; else `buf_len = buf_len.saturating_add(n)` and return `NeedMore`.
- `Eof`: set `eof_seen = true`; if `buf_len == 0`, set `closed = true` and return `DrainedEof`; else return `NeedMore`.
- `PopFrame(n)`: if `n > 0 && buf_len >= n`, subtract `n` from `buf_len`, set `closed = true` if `eof_seen && buf_len == 0`, and return `Emit(n)`; else if `eof_seen && buf_len == 0`, set `closed = true` and return `DrainedEof`; else return `NeedMore`.
Doc tests: `Feed(6)`->`NeedMore`; `Eof`->`NeedMore`; `PopFrame(6)`->`Emit(6)` (`closed==true`).
Output ONLY `pub fn step(&mut self, cmd: DecodeCmd) -> DecodeStep { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum DecodeCmd { Feed(usize), Eof, PopFrame(usize) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum DecodeStep { NeedMore, Emit(usize), DrainedEof, ClosedErr }
#[allow(dead_code)] pub struct DecoderDrain { pub buf_len: usize, pub eof_seen: bool, pub closed: bool }",
        gold_fn: "pub fn step(&mut self, cmd: DecodeCmd) -> DecodeStep {
    if self.closed {
        return DecodeStep::ClosedErr;
    }
    match cmd {
        DecodeCmd::Feed(n) => {
            if self.eof_seen {
                DecodeStep::ClosedErr
            } else {
                self.buf_len = self.buf_len.saturating_add(n);
                DecodeStep::NeedMore
            }
        }
        DecodeCmd::Eof => {
            self.eof_seen = true;
            if self.buf_len == 0 {
                self.closed = true;
                DecodeStep::DrainedEof
            } else {
                DecodeStep::NeedMore
            }
        }
        DecodeCmd::PopFrame(n) => {
            if n > 0 && self.buf_len >= n {
                self.buf_len -= n;
                if self.eof_seen && self.buf_len == 0 {
                    self.closed = true;
                }
                DecodeStep::Emit(n)
            } else if self.eof_seen && self.buf_len == 0 {
                self.closed = true;
                DecodeStep::DrainedEof
            } else {
                DecodeStep::NeedMore
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_eof_drain() {
    let mut d = DecoderDrain { buf_len: 0, eof_seen: false, closed: false };
    assert_eq!(d.step(DecodeCmd::Feed(7)), DecodeStep::NeedMore);
    assert_eq!(d.step(DecodeCmd::Eof), DecodeStep::NeedMore);
    assert_eq!(d.step(DecodeCmd::Feed(1)), DecodeStep::ClosedErr);
    assert_eq!(d.step(DecodeCmd::PopFrame(4)), DecodeStep::Emit(4));
    assert!(!d.closed);
    assert_eq!(d.step(DecodeCmd::PopFrame(5)), DecodeStep::NeedMore);
    assert_eq!(d.step(DecodeCmd::PopFrame(3)), DecodeStep::Emit(3));
    assert!(d.closed);
    assert_eq!(d.step(DecodeCmd::PopFrame(1)), DecodeStep::ClosedErr);
    let mut d2 = DecoderDrain { buf_len: 0, eof_seen: false, closed: false };
    assert_eq!(d2.step(DecodeCmd::Eof), DecodeStep::DrainedEof);
    assert!(d2.closed);
}",
    },
    SansIoTask {
        task_id: "sansio-tr-02",
        split: SansIoSplit::Train,
        mechanism: "epoch_fencing",
        struct_name: "EpochFence",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (epoch fencing):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FenceMsg { Write { epoch: u64 }, AdvanceEpoch(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FenceVerdict { Allowed, RejectedStale, Fenced }
pub struct EpochFence { pub active_epoch: u64, pub fenced: bool }
```
Implement `pub fn step(&mut self, msg: FenceMsg) -> FenceVerdict`:
- `AdvanceEpoch(e)`: if `e > self.active_epoch`, set `active_epoch = e`, `fenced = false`, return `Allowed`; else return `RejectedStale`.
- `Write { epoch }`: if `fenced`, return `Fenced`; if `epoch == active_epoch`, return `Allowed`; if `epoch < active_epoch`, return `RejectedStale`; if `epoch > active_epoch`, set `fenced = true` and return `Fenced`.
Doc tests: `EpochFence{active_epoch:2,fenced:false}.step(Write{epoch:1})`->`RejectedStale`; `Write{epoch:3}`->`Fenced` (`fenced==true`); `AdvanceEpoch(4)`->`Allowed`.
Output ONLY `pub fn step(&mut self, msg: FenceMsg) -> FenceVerdict { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum FenceMsg { Write { epoch: u64 }, AdvanceEpoch(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum FenceVerdict { Allowed, RejectedStale, Fenced }
#[allow(dead_code)] pub struct EpochFence { pub active_epoch: u64, pub fenced: bool }",
        gold_fn: "pub fn step(&mut self, msg: FenceMsg) -> FenceVerdict {
    match msg {
        FenceMsg::AdvanceEpoch(e) => {
            if e > self.active_epoch {
                self.active_epoch = e;
                self.fenced = false;
                FenceVerdict::Allowed
            } else {
                FenceVerdict::RejectedStale
            }
        }
        FenceMsg::Write { epoch } => {
            if self.fenced || epoch > self.active_epoch {
                self.fenced = true;
                FenceVerdict::Fenced
            } else if epoch < self.active_epoch {
                FenceVerdict::RejectedStale
            } else {
                FenceVerdict::Allowed
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_epoch_fence() {
    let mut f = EpochFence { active_epoch: 2, fenced: false };
    assert_eq!(f.step(FenceMsg::Write { epoch: 2 }), FenceVerdict::Allowed);
    assert_eq!(f.step(FenceMsg::Write { epoch: 1 }), FenceVerdict::RejectedStale);
    assert!(!f.fenced);
    assert_eq!(f.step(FenceMsg::Write { epoch: 3 }), FenceVerdict::Fenced);
    assert!(f.fenced);
    assert_eq!(f.step(FenceMsg::Write { epoch: 2 }), FenceVerdict::Fenced);
    assert_eq!(f.step(FenceMsg::AdvanceEpoch(2)), FenceVerdict::RejectedStale);
    assert_eq!(f.step(FenceMsg::AdvanceEpoch(4)), FenceVerdict::Allowed);
    assert_eq!(f.step(FenceMsg::Write { epoch: 4 }), FenceVerdict::Allowed);
}",
    },
    SansIoTask {
        task_id: "sansio-tr-03",
        split: SansIoSplit::Train,
        mechanism: "retry_backoff_cap",
        struct_name: "RetryBackoff",
        fn_name: "allow",
        user_prompt: "Pure-Rust Sans-I/O task (retry backoff cap):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetryOut { WaitMs(u64), Exhausted }
pub struct RetryBackoff { pub base_ms: u64, pub max_ms: u64, pub attempt: u32, pub max_attempts: u32 }
```
Implement `pub fn allow(&mut self, succeeded: bool) -> RetryOut`:
- If `succeeded`: reset `attempt = 0` and return `WaitMs(0)`.
- Else if `attempt >= max_attempts`: return `Exhausted`.
- Else compute `shift = attempt.min(30)`, `delay = base_ms.saturating_mul(1u64 << shift).min(max_ms)`, increment `attempt += 1`, return `WaitMs(delay)`.
Doc tests: `base_ms=100,max_ms=350,attempt=0,max_attempts=3`: `allow(false)`->`WaitMs(100)`, `WaitMs(200)`, `WaitMs(350)`, `Exhausted`; `allow(true)`->`WaitMs(0)`.
Output ONLY `pub fn allow(&mut self, succeeded: bool) -> RetryOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum RetryOut { WaitMs(u64), Exhausted }
#[allow(dead_code)] pub struct RetryBackoff { pub base_ms: u64, pub max_ms: u64, pub attempt: u32, pub max_attempts: u32 }",
        gold_fn: "pub fn allow(&mut self, succeeded: bool) -> RetryOut {
    if succeeded {
        self.attempt = 0;
        return RetryOut::WaitMs(0);
    }
    if self.attempt >= self.max_attempts {
        return RetryOut::Exhausted;
    }
    let delay = self.base_ms.saturating_mul(1u64 << self.attempt.min(30)).min(self.max_ms);
    self.attempt += 1;
    RetryOut::WaitMs(delay)
}",
        held_out_tests: "#[test] fn test_retry_backoff() {
    let mut r = RetryBackoff { base_ms: 100, max_ms: 350, attempt: 0, max_attempts: 3 };
    assert_eq!(r.allow(false), RetryOut::WaitMs(100));
    assert_eq!(r.allow(false), RetryOut::WaitMs(200));
    assert_eq!(r.allow(false), RetryOut::WaitMs(350));
    assert_eq!(r.allow(false), RetryOut::Exhausted);
    assert_eq!(r.allow(true), RetryOut::WaitMs(0));
    assert_eq!(r.attempt, 0);
    assert_eq!(r.allow(false), RetryOut::WaitMs(100));
}",
    },
];
