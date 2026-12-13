//! Fresh Sans-I/O Bench-48 chunk 02 (Flow Control & Congestion: tasks 04..07).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_02: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-04",
        split: SansIoSplit::Holdout,
        mechanism: "aimd_congestion_window",
        struct_name: "AimdCwnd",
        fn_name: "on_event",
        user_prompt: "Pure-Rust Sans-I/O task (AIMD congestion window controller):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CwndEvt { AckBytes(u32), PacketLoss }
pub struct AimdCwnd { pub cwnd: u32, pub ssthresh: u32, pub mss: u32, pub min_cwnd: u32, pub max_cwnd: u32 }
```
Implement `pub fn on_event(&mut self, ev: CwndEvt) -> u32`:
- `PacketLoss`: set `ssthresh = (cwnd / 2).max(min_cwnd)`, set `cwnd = ssthresh`, return `cwnd`.
- `AckBytes(n)`: if `cwnd < ssthresh`, `cwnd = cwnd.saturating_add(n.min(mss))` (slow start); else compute `inc = ((u64::from(mss) * u64::from(n)) / u64::from(cwnd.max(1))).max(1) as u32`, `cwnd = cwnd.saturating_add(inc)`. Clamp `cwnd = cwnd.min(max_cwnd)` and return `cwnd`.
Output ONLY `pub fn on_event(&mut self, ev: CwndEvt) -> u32 { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CwndEvt { AckBytes(u32), PacketLoss }
#[allow(dead_code)] pub struct AimdCwnd { pub cwnd: u32, pub ssthresh: u32, pub mss: u32, pub min_cwnd: u32, pub max_cwnd: u32 }",
        gold_fn: "pub fn on_event(&mut self, ev: CwndEvt) -> u32 {
    match ev {
        CwndEvt::PacketLoss => {
            self.ssthresh = (self.cwnd / 2).max(self.min_cwnd);
            self.cwnd = self.ssthresh;
        }
        CwndEvt::AckBytes(n) => {
            if self.cwnd < self.ssthresh {
                self.cwnd = self.cwnd.saturating_add(n.min(self.mss));
            } else {
                let inc = ((u64::from(self.mss) * u64::from(n)) / u64::from(self.cwnd.max(1))).max(1) as u32;
                self.cwnd = self.cwnd.saturating_add(inc);
            }
            self.cwnd = self.cwnd.min(self.max_cwnd);
        }
    }
    self.cwnd
}",
        held_out_tests: "#[test] fn test_aimd_cwnd() {
    let mut c = AimdCwnd { cwnd: 1000, ssthresh: 2500, mss: 1000, min_cwnd: 1000, max_cwnd: 10000 };
    assert_eq!(c.on_event(CwndEvt::AckBytes(1000)), 2000);
    assert_eq!(c.on_event(CwndEvt::AckBytes(1000)), 3000);
    assert_eq!(c.on_event(CwndEvt::AckBytes(3000)), 4000);
    assert_eq!(c.on_event(CwndEvt::PacketLoss), 2000);
    assert_eq!(c.ssthresh, 2000);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-05",
        split: SansIoSplit::Holdout,
        mechanism: "edt_packet_pacing",
        struct_name: "PacingShaper",
        fn_name: "schedule",
        user_prompt: "Pure-Rust Sans-I/O task (EDT earliest-departure-time packet pacer):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PaceDecision { SendAt(u64), DropMaxHorizon }
pub struct PacingShaper { pub next_send_ns: u64, pub ns_per_byte: u64, pub max_horizon_ns: u64 }
```
Implement `pub fn schedule(&mut self, now_ns: u64, pkt_bytes: u64) -> PaceDecision`:
- Let `depart = self.next_send_ns.max(now_ns)`.
- If `depart.saturating_sub(now_ns) > self.max_horizon_ns`, return `DropMaxHorizon`.
- Set `self.next_send_ns = depart.saturating_add(pkt_bytes.saturating_mul(self.ns_per_byte))`.
- Return `SendAt(depart)`.
Output ONLY `pub fn schedule(&mut self, now_ns: u64, pkt_bytes: u64) -> PaceDecision { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum PaceDecision { SendAt(u64), DropMaxHorizon }
#[allow(dead_code)] pub struct PacingShaper { pub next_send_ns: u64, pub ns_per_byte: u64, pub max_horizon_ns: u64 }",
        gold_fn: "pub fn schedule(&mut self, now_ns: u64, pkt_bytes: u64) -> PaceDecision {
    let depart = self.next_send_ns.max(now_ns);
    if depart.saturating_sub(now_ns) > self.max_horizon_ns {
        return PaceDecision::DropMaxHorizon;
    }
    self.next_send_ns = depart.saturating_add(pkt_bytes.saturating_mul(self.ns_per_byte));
    PaceDecision::SendAt(depart)
}",
        held_out_tests: "#[test] fn test_pacing_shaper() {
    let mut p = PacingShaper { next_send_ns: 0, ns_per_byte: 10, max_horizon_ns: 500 };
    assert_eq!(p.schedule(100, 30), PaceDecision::SendAt(100));
    assert_eq!(p.schedule(120, 40), PaceDecision::SendAt(400));
    assert_eq!(p.schedule(150, 10), PaceDecision::DropMaxHorizon);
    assert_eq!(p.schedule(400, 10), PaceDecision::SendAt(800));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-06",
        split: SansIoSplit::Holdout,
        mechanism: "two_level_stream_quota",
        struct_name: "StreamQuotaMux",
        fn_name: "take",
        user_prompt: "Pure-Rust Sans-I/O task (two-level connection + stream send quota):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuotaRes { Granted(u32), BlockedConn, BlockedStream, BadStream }
pub struct StreamQuotaMux { pub conn_rem: u32, pub stream_rem: [u32; 4] }
```
Implement `pub fn take(&mut self, sid: usize, want: u32) -> QuotaRes`:
- If `sid >= 4`, return `BadStream`.
- If `self.conn_rem == 0`, return `BlockedConn`.
- If `self.stream_rem[sid] == 0`, return `BlockedStream`.
- Let `grant = want.min(self.conn_rem).min(self.stream_rem[sid])`.
- Subtract `grant` from both `conn_rem` and `stream_rem[sid]`, and return `Granted(grant)`.
Output ONLY `pub fn take(&mut self, sid: usize, want: u32) -> QuotaRes { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum QuotaRes { Granted(u32), BlockedConn, BlockedStream, BadStream }
#[allow(dead_code)] pub struct StreamQuotaMux { pub conn_rem: u32, pub stream_rem: [u32; 4] }",
        gold_fn: "pub fn take(&mut self, sid: usize, want: u32) -> QuotaRes {
    if sid >= 4 {
        return QuotaRes::BadStream;
    }
    if self.conn_rem == 0 {
        return QuotaRes::BlockedConn;
    }
    if self.stream_rem[sid] == 0 {
        return QuotaRes::BlockedStream;
    }
    let grant = want.min(self.conn_rem).min(self.stream_rem[sid]);
    self.conn_rem -= grant;
    self.stream_rem[sid] -= grant;
    QuotaRes::Granted(grant)
}",
        held_out_tests: "#[test] fn test_stream_quota_mux() {
    let mut q = StreamQuotaMux { conn_rem: 100, stream_rem: [60, 0, 80, 10] };
    assert_eq!(q.take(4, 10), QuotaRes::BadStream);
    assert_eq!(q.take(1, 10), QuotaRes::BlockedStream);
    assert_eq!(q.take(0, 80), QuotaRes::Granted(60));
    assert_eq!(q.take(2, 50), QuotaRes::Granted(40));
    assert_eq!(q.take(2, 1), QuotaRes::BlockedConn);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-07",
        split: SansIoSplit::Holdout,
        mechanism: "ecn_hysteresis_marker",
        struct_name: "EcnMarkTracker",
        fn_name: "observe_depth",
        user_prompt: "Pure-Rust Sans-I/O task (hysteresis ECN congestion marker):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EcnVerdict { Clean, MarkCe, DropTail }
pub struct EcnMarkTracker { pub ce_low: u32, pub ce_high: u32, pub drop_at: u32, pub marking: bool, pub marked_count: u64 }
```
Implement `pub fn observe_depth(&mut self, q_depth: u32) -> EcnVerdict`:
- If `q_depth >= self.drop_at`, return `DropTail`.
- If `q_depth >= self.ce_high`, set `self.marking = true`.
- Else if `q_depth <= self.ce_low`, set `self.marking = false`.
- If `self.marking`: `self.marked_count += 1; EcnVerdict::MarkCe` else `EcnVerdict::Clean`.
Output ONLY `pub fn observe_depth(&mut self, q_depth: u32) -> EcnVerdict { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum EcnVerdict { Clean, MarkCe, DropTail }
#[allow(dead_code)] pub struct EcnMarkTracker { pub ce_low: u32, pub ce_high: u32, pub drop_at: u32, pub marking: bool, pub marked_count: u64 }",
        gold_fn: "pub fn observe_depth(&mut self, q_depth: u32) -> EcnVerdict {
    if q_depth >= self.drop_at {
        return EcnVerdict::DropTail;
    }
    if q_depth >= self.ce_high {
        self.marking = true;
    } else if q_depth <= self.ce_low {
        self.marking = false;
    }
    if self.marking {
        self.marked_count += 1;
        EcnVerdict::MarkCe
    } else {
        EcnVerdict::Clean
    }
}",
        held_out_tests: "#[test] fn test_ecn_tracker() {
    let mut e = EcnMarkTracker { ce_low: 10, ce_high: 30, drop_at: 60, marking: false, marked_count: 0 };
    assert_eq!(e.observe_depth(20), EcnVerdict::Clean);
    assert_eq!(e.observe_depth(30), EcnVerdict::MarkCe);
    assert_eq!(e.observe_depth(15), EcnVerdict::MarkCe);
    assert_eq!(e.observe_depth(10), EcnVerdict::Clean);
    assert_eq!(e.observe_depth(60), EcnVerdict::DropTail);
    assert_eq!(e.marked_count, 2);
}",
    },
];
