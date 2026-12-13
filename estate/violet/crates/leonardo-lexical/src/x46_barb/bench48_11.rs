//! Fresh Sans-I/O Bench-48 chunk 11 (Circuit Health, Failover & Supervision: tasks 40..43).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_11: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-40",
        split: SansIoSplit::Holdout,
        mechanism: "sliding_8bucket_error_trip",
        struct_name: "SlidingErrorWindow",
        fn_name: "record",
        user_prompt: "Pure-Rust Sans-I/O task (8-bucket sliding error-rate trip evaluator):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WinOut { Healthy, Tripped { errors: u32, total: u32 } }
pub struct SlidingErrorWindow { pub ok_buckets: [u32; 8], pub err_buckets: [u32; 8], pub cur_idx: usize, pub cur_tick: u64, pub min_samples: u32, pub trip_pct: u32 }
```
Implement `pub fn record(&mut self, tick: u64, is_err: bool) -> WinOut`:
- If `tick > self.cur_tick`: let `adv = (tick - self.cur_tick).min(8) as usize`; for `1..=adv`, advance `cur_idx = (cur_idx + 1) % 8` and zero `ok_buckets[cur_idx] = 0; err_buckets[cur_idx] = 0;`; set `self.cur_tick = tick`.
- Increment `err_buckets[cur_idx]` if `is_err` else `ok_buckets[cur_idx]`.
- Sum `errs` and `tot = oks + errs` over all 8 buckets.
- Return `Tripped { errors: errs, total: tot }` iff `tot >= min_samples && errs.saturating_mul(100) >= tot.saturating_mul(trip_pct)`, else `Healthy`.
Output ONLY `pub fn record(&mut self, tick: u64, is_err: bool) -> WinOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum WinOut { Healthy, Tripped { errors: u32, total: u32 } }
#[allow(dead_code)] pub struct SlidingErrorWindow { pub ok_buckets: [u32; 8], pub err_buckets: [u32; 8], pub cur_idx: usize, pub cur_tick: u64, pub min_samples: u32, pub trip_pct: u32 }",
        gold_fn: "pub fn record(&mut self, tick: u64, is_err: bool) -> WinOut {
    if tick > self.cur_tick {
        let adv = (tick - self.cur_tick).min(8) as usize;
        for _ in 0..adv {
            self.cur_idx = (self.cur_idx + 1) % 8;
            self.ok_buckets[self.cur_idx] = 0;
            self.err_buckets[self.cur_idx] = 0;
        }
        self.cur_tick = tick;
    }
    if is_err {
        self.err_buckets[self.cur_idx] += 1;
    } else {
        self.ok_buckets[self.cur_idx] += 1;
    }
    let errs: u32 = self.err_buckets.iter().sum();
    let oks: u32 = self.ok_buckets.iter().sum();
    let tot = errs + oks;
    if tot >= self.min_samples && errs.saturating_mul(100) >= tot.saturating_mul(self.trip_pct) {
        WinOut::Tripped { errors: errs, total: tot }
    } else {
        WinOut::Healthy
    }
}",
        held_out_tests: "#[test] fn test_sliding_error_window() {
    let mut w = SlidingErrorWindow { ok_buckets: [0; 8], err_buckets: [0; 8], cur_idx: 0, cur_tick: 0, min_samples: 4, trip_pct: 50 };
    assert_eq!(w.record(0, true), WinOut::Healthy);
    assert_eq!(w.record(1, true), WinOut::Healthy);
    assert_eq!(w.record(2, false), WinOut::Healthy);
    assert_eq!(w.record(3, false), WinOut::Tripped { errors: 2, total: 4 });
    assert_eq!(w.record(10, false), WinOut::Healthy);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-41",
        split: SansIoSplit::Holdout,
        mechanism: "primary_replica_failover_ranker",
        struct_name: "ReplicaHealthRanker",
        fn_name: "update",
        user_prompt: "Pure-Rust Sans-I/O task (2-node primary/secondary health failover ranker):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProbeRes { Ok(usize), Fail(usize) }
pub struct ReplicaHealthRanker { pub active: usize, pub consec_fail: [u8; 2], pub trip_threshold: u8 }
```
Implement `pub fn update(&mut self, res: ProbeRes) -> Option<usize>`:
- `Ok(id)` (if `id < 2`): `consec_fail[id] = 0`.
- `Fail(id)` (if `id < 2`): `consec_fail[id] = consec_fail[id].saturating_add(1)`; if `id == active && consec_fail[id] >= trip_threshold && consec_fail[1 - id] < trip_threshold` { `active = 1 - id;` }.
- Return `Some(active)` iff `consec_fail[active] < trip_threshold`, else `None` (both unhealthy).
Output ONLY `pub fn update(&mut self, res: ProbeRes) -> Option<usize> { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ProbeRes { Ok(usize), Fail(usize) }
#[allow(dead_code)] pub struct ReplicaHealthRanker { pub active: usize, pub consec_fail: [u8; 2], pub trip_threshold: u8 }",
        gold_fn: "pub fn update(&mut self, res: ProbeRes) -> Option<usize> {
    match res {
        ProbeRes::Ok(id) if id < 2 => self.consec_fail[id] = 0,
        ProbeRes::Fail(id) if id < 2 => {
            self.consec_fail[id] = self.consec_fail[id].saturating_add(1);
            if id == self.active && self.consec_fail[id] >= self.trip_threshold && self.consec_fail[1 - id] < self.trip_threshold {
                self.active = 1 - id;
            }
        }
        _ => {}
    }
    if self.consec_fail[self.active] < self.trip_threshold {
        Some(self.active)
    } else {
        None
    }
}",
        held_out_tests: "#[test] fn test_replica_failover() {
    let mut r = ReplicaHealthRanker { active: 0, consec_fail: [0, 0], trip_threshold: 2 };
    assert_eq!(r.update(ProbeRes::Fail(0)), Some(0));
    assert_eq!(r.update(ProbeRes::Fail(0)), Some(1));
    assert_eq!(r.update(ProbeRes::Fail(1)), Some(1));
    assert_eq!(r.update(ProbeRes::Fail(1)), None);
    assert_eq!(r.update(ProbeRes::Ok(1)), Some(1));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-42",
        split: SansIoSplit::Holdout,
        mechanism: "otp_supervisor_restart_intensity",
        struct_name: "RestartIntensityGuard",
        fn_name: "on_crash",
        user_prompt: "Pure-Rust Sans-I/O task (Erlang/OTP supervisor max-restarts-in-period guard):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SupAction { Restart, EscalateShutdown }
pub struct RestartIntensityGuard { pub window_ms: u64, pub max_restarts: usize, pub timestamps: [u64; 4], pub len: usize }
```
Implement `pub fn on_crash(&mut self, now_ms: u64) -> SupAction`:
- Keep only timestamps `t` with `now_ms.saturating_sub(t) <= self.window_ms` (compact `timestamps[..len]`).
- If `len >= self.max_restarts.min(4)`, return `EscalateShutdown` (exceeds allowed restarts within period).
- Append `now_ms` into `timestamps[len]; len += 1;` and return `Restart`.
Output ONLY `pub fn on_crash(&mut self, now_ms: u64) -> SupAction { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum SupAction { Restart, EscalateShutdown }
#[allow(dead_code)] pub struct RestartIntensityGuard { pub window_ms: u64, pub max_restarts: usize, pub timestamps: [u64; 4], pub len: usize }",
        gold_fn: "pub fn on_crash(&mut self, now_ms: u64) -> SupAction {
    let mut keep = 0usize;
    for i in 0..self.len.min(4) {
        if now_ms.saturating_sub(self.timestamps[i]) <= self.window_ms {
            self.timestamps[keep] = self.timestamps[i];
            keep += 1;
        }
    }
    self.len = keep;
    if self.len >= self.max_restarts.min(4) {
        return SupAction::EscalateShutdown;
    }
    self.timestamps[self.len] = now_ms;
    self.len += 1;
    SupAction::Restart
}",
        held_out_tests: "#[test] fn test_restart_intensity() {
    let mut g = RestartIntensityGuard { window_ms: 100, max_restarts: 2, timestamps: [0; 4], len: 0 };
    assert_eq!(g.on_crash(10), SupAction::Restart);
    assert_eq!(g.on_crash(50), SupAction::Restart);
    assert_eq!(g.on_crash(60), SupAction::EscalateShutdown);
    assert_eq!(g.on_crash(160), SupAction::Restart);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-43",
        split: SansIoSplit::Holdout,
        mechanism: "graceful_drain_deadline_gate",
        struct_name: "DrainShutdownGate",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (graceful inflight drain with force-close deadline):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DrainEvt { ReqStart, ReqDone, BeginDrain { now_ms: u64, grace_ms: u64 }, Tick(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DrainState { Serving(u32), Draining(u32), CleanStop, ForcedStop }
pub struct DrainShutdownGate { pub inflight: u32, pub deadline_ms: Option<u64>, pub stopped: Option<DrainState> }
```
Implement `pub fn step(&mut self, ev: DrainEvt) -> DrainState`:
- If `self.stopped` contains `Some(st)`, immediately yield `st`.
- `ReqStart`: when `deadline_ms` is absent, increment `inflight` returning `Serving(inflight)`, else return `Draining(inflight)`.
- `ReqDone`: decrement `inflight` with saturation; when `deadline_ms` is present and `inflight == 0` latch `stopped = Some(CleanStop)` returning `CleanStop`, else `Draining(inflight)` when draining or `Serving(inflight)`.
- `BeginDrain { now_ms, grace_ms }`: when `inflight == 0` latch `CleanStop`; otherwise initialize `deadline_ms` once via `now_ms.saturating_add(grace_ms)` returning `Draining(inflight)`.
- `Tick(now)`: read `deadline_ms`; when active (`Some(dl)`), emit `CleanStop` if `inflight == 0`, else `ForcedStop` if `now >= dl`, else `Draining(inflight)`; when inactive emit `Serving(inflight)`.
Output ONLY `pub fn step(&mut self, ev: DrainEvt) -> DrainState { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum DrainEvt { ReqStart, ReqDone, BeginDrain { now_ms: u64, grace_ms: u64 }, Tick(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum DrainState { Serving(u32), Draining(u32), CleanStop, ForcedStop }
#[allow(dead_code)] pub struct DrainShutdownGate { pub inflight: u32, pub deadline_ms: Option<u64>, pub stopped: Option<DrainState> }",
        gold_fn: "pub fn step(&mut self, ev: DrainEvt) -> DrainState {
    if let Some(st) = self.stopped {
        return st;
    }
    match ev {
        DrainEvt::ReqStart => {
            if self.deadline_ms.is_none() {
                self.inflight += 1;
                DrainState::Serving(self.inflight)
            } else {
                DrainState::Draining(self.inflight)
            }
        }
        DrainEvt::ReqDone => {
            self.inflight = self.inflight.saturating_sub(1);
            if self.deadline_ms.is_some() {
                if self.inflight == 0 {
                    self.stopped = Some(DrainState::CleanStop);
                    DrainState::CleanStop
                } else {
                    DrainState::Draining(self.inflight)
                }
            } else {
                DrainState::Serving(self.inflight)
            }
        }
        DrainEvt::BeginDrain { now_ms, grace_ms } => {
            if self.inflight == 0 {
                self.stopped = Some(DrainState::CleanStop);
                DrainState::CleanStop
            } else {
                if self.deadline_ms.is_none() {
                    self.deadline_ms = Some(now_ms.saturating_add(grace_ms));
                }
                DrainState::Draining(self.inflight)
            }
        }
        DrainEvt::Tick(now) => {
            if let Some(dl) = self.deadline_ms {
                if self.inflight == 0 {
                    self.stopped = Some(DrainState::CleanStop);
                    DrainState::CleanStop
                } else if now >= dl {
                    self.stopped = Some(DrainState::ForcedStop);
                    DrainState::ForcedStop
                } else {
                    DrainState::Draining(self.inflight)
                }
            } else {
                DrainState::Serving(self.inflight)
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_drain_shutdown() {
    let mut g = DrainShutdownGate { inflight: 0, deadline_ms: None, stopped: None };
    assert_eq!(g.step(DrainEvt::ReqStart), DrainState::Serving(1));
    assert_eq!(g.step(DrainEvt::BeginDrain { now_ms: 10, grace_ms: 50 }), DrainState::Draining(1));
    assert_eq!(g.step(DrainEvt::ReqStart), DrainState::Draining(1));
    assert_eq!(g.step(DrainEvt::Tick(59)), DrainState::Draining(1));
    assert_eq!(g.step(DrainEvt::Tick(60)), DrainState::ForcedStop);
    let mut g2 = DrainShutdownGate { inflight: 1, deadline_ms: None, stopped: None };
    assert_eq!(g2.step(DrainEvt::BeginDrain { now_ms: 0, grace_ms: 10 }), DrainState::Draining(1));
    assert_eq!(g2.step(DrainEvt::ReqDone), DrainState::CleanStop);
}",
    },
];
