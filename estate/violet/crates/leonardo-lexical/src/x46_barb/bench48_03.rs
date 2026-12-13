//! Fresh Sans-I/O Bench-48 chunk 03 (Reliability & Retransmission: tasks 08..11).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_03: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-08",
        split: SansIoSplit::Holdout,
        mechanism: "rfc6298_rtt_estimator",
        struct_name: "RttEstimator",
        fn_name: "sample_us",
        user_prompt: "Pure-Rust Sans-I/O task (RFC 6298 integer SRTT/RTTVAR/RTO estimator):
```rust
pub struct RttEstimator { pub has_sample: bool, pub srtt_us: u64, pub rttvar_us: u64, pub min_rto_us: u64, pub max_rto_us: u64 }
```
Implement `pub fn sample_us(&mut self, rtt_us: u64) -> u64`:
- If `!has_sample`: `has_sample = true; srtt_us = rtt_us; rttvar_us = rtt_us / 2;`.
- Else: `let err = srtt_us.abs_diff(rtt_us); rttvar_us = (3 * rttvar_us + err) / 4; srtt_us = (7 * srtt_us + rtt_us) / 8;`.
- Return `srtt_us.saturating_add(4 * rttvar_us).clamp(min_rto_us, max_rto_us)`.
Output ONLY `pub fn sample_us(&mut self, rtt_us: u64) -> u64 { ... }`.",
        harness_preamble: "#[allow(dead_code)] pub struct RttEstimator { pub has_sample: bool, pub srtt_us: u64, pub rttvar_us: u64, pub min_rto_us: u64, pub max_rto_us: u64 }",
        gold_fn: "pub fn sample_us(&mut self, rtt_us: u64) -> u64 {
    if !self.has_sample {
        self.has_sample = true;
        self.srtt_us = rtt_us;
        self.rttvar_us = rtt_us / 2;
    } else {
        let err = self.srtt_us.abs_diff(rtt_us);
        self.rttvar_us = (3 * self.rttvar_us + err) / 4;
        self.srtt_us = (7 * self.srtt_us + rtt_us) / 8;
    }
    self.srtt_us.saturating_add(4 * self.rttvar_us).clamp(self.min_rto_us, self.max_rto_us)
}",
        held_out_tests: "#[test] fn test_rtt_estimator() {
    let mut r = RttEstimator { has_sample: false, srtt_us: 0, rttvar_us: 0, min_rto_us: 1000, max_rto_us: 50000 };
    assert_eq!(r.sample_us(10000), 30000);
    assert_eq!(r.sample_us(10000), 25000);
    assert_eq!(r.sample_us(200), 29823);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-09",
        split: SansIoSplit::Holdout,
        mechanism: "dup_ack_fast_retransmit",
        struct_name: "FastRetransmit",
        fn_name: "on_ack",
        user_prompt: "Pure-Rust Sans-I/O task (3-dup-ack fast retransmit FSM):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FastRetxOut { Advance, DupIgnored, TriggerRetransmit(u64), ExitRecovery }
pub struct FastRetransmit { pub highest_ack: u64, pub highest_sent: u64, pub dup_count: u32, pub recover_seq: Option<u64> }
```
Implement `pub fn on_ack(&mut self, ack: u64) -> FastRetxOut`:
- If `ack > self.highest_ack`: `self.highest_ack = ack; self.dup_count = 0;`; if `let Some(rec) = self.recover_seq` && `ack >= rec` { `self.recover_seq = None; return ExitRecovery;` }; return `Advance`.
- Else if `ack == self.highest_ack`: `self.dup_count += 1;`; if `self.dup_count == 3 && self.recover_seq.is_none()` { `self.recover_seq = Some(self.highest_sent); return TriggerRetransmit(ack);` }; return `DupIgnored`.
- Else (`ack < highest_ack`): return `DupIgnored`.
Output ONLY `pub fn on_ack(&mut self, ack: u64) -> FastRetxOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum FastRetxOut { Advance, DupIgnored, TriggerRetransmit(u64), ExitRecovery }
#[allow(dead_code)] pub struct FastRetransmit { pub highest_ack: u64, pub highest_sent: u64, pub dup_count: u32, pub recover_seq: Option<u64> }",
        gold_fn: "pub fn on_ack(&mut self, ack: u64) -> FastRetxOut {
    if ack > self.highest_ack {
        self.highest_ack = ack;
        self.dup_count = 0;
        if let Some(rec) = self.recover_seq && ack >= rec {
            self.recover_seq = None;
            return FastRetxOut::ExitRecovery;
        }
        FastRetxOut::Advance
    } else if ack == self.highest_ack {
        self.dup_count += 1;
        if self.dup_count == 3 && self.recover_seq.is_none() {
            self.recover_seq = Some(self.highest_sent);
            FastRetxOut::TriggerRetransmit(ack)
        } else {
            FastRetxOut::DupIgnored
        }
    } else {
        FastRetxOut::DupIgnored
    }
}",
        held_out_tests: "#[test] fn test_fast_retransmit() {
    let mut f = FastRetransmit { highest_ack: 10, highest_sent: 16, dup_count: 0, recover_seq: None };
    assert_eq!(f.on_ack(9), FastRetxOut::DupIgnored);
    assert_eq!(f.on_ack(10), FastRetxOut::DupIgnored);
    assert_eq!(f.on_ack(10), FastRetxOut::DupIgnored);
    assert_eq!(f.on_ack(10), FastRetxOut::TriggerRetransmit(10));
    assert_eq!(f.on_ack(12), FastRetxOut::Advance);
    assert_eq!(f.on_ack(16), FastRetxOut::ExitRecovery);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-10",
        split: SansIoSplit::Holdout,
        mechanism: "sack_interval_merger",
        struct_name: "SackRangeTracker",
        fn_name: "insert_range",
        user_prompt: "Pure-Rust Sans-I/O task (bounded 4-slot SACK interval merger):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SeqSpan { pub start: u64, pub end: u64 }
pub struct SackRangeTracker { pub spans: [Option<SeqSpan>; 4] }
```
Implement `pub fn insert_range(&mut self, mut lo: u64, mut hi: u64) -> usize`:
- If `lo >= hi`, return current active count.
- Merge with any existing `Some(s)` overlapping or adjacent (`!(s.end < lo || hi < s.start)`): expand `lo = lo.min(s.start)`, `hi = hi.max(s.end)`, clear that slot to `None`.
- Compact active `Some` spans sorted by `start` together with `SeqSpan { start: lo, end: hi }` into the first `<= 4` slots (if >4 spans, drop the lowest-`start` oldest span so the 4 highest spans remain). Return number of `Some` spans.
Output ONLY `pub fn insert_range(&mut self, mut lo: u64, mut hi: u64) -> usize { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub struct SeqSpan { pub start: u64, pub end: u64 }
#[allow(dead_code)] pub struct SackRangeTracker { pub spans: [Option<SeqSpan>; 4] }",
        gold_fn: "pub fn insert_range(&mut self, mut lo: u64, mut hi: u64) -> usize {
    if lo >= hi {
        return self.spans.iter().filter(|s| s.is_some()).count();
    }
    let mut kept = [SeqSpan { start: 0, end: 0 }; 5];
    let mut n = 0usize;
    for slot in &self.spans {
        if let Some(s) = *slot {
            if s.end < lo || hi < s.start {
                kept[n] = s;
                n += 1;
            } else {
                lo = lo.min(s.start);
                hi = hi.max(s.end);
            }
        }
    }
    kept[n] = SeqSpan { start: lo, end: hi };
    n += 1;
    kept[..n].sort_by_key(|s| s.start);
    let drop = n.saturating_sub(4);
    self.spans = [None; 4];
    let count = n - drop;
    for (i, item) in kept[drop..n].iter().copied().enumerate() {
        self.spans[i] = Some(item);
    }
    count
}",
        held_out_tests: "#[test] fn test_sack_range_tracker() {
    let mut t = SackRangeTracker { spans: [None; 4] };
    assert_eq!(t.insert_range(10, 15), 1);
    assert_eq!(t.insert_range(20, 25), 2);
    assert_eq!(t.insert_range(15, 20), 1);
    assert_eq!(t.spans[0], Some(SeqSpan { start: 10, end: 25 }));
    for k in 1..=4 { t.insert_range(k * 100, k * 100 + 5); }
    assert_eq!(t.insert_range(500, 505), 4);
    assert_eq!(t.spans[0], Some(SeqSpan { start: 200, end: 205 }));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-11",
        split: SansIoSplit::Holdout,
        mechanism: "zero_window_persist_probe",
        struct_name: "ZeroWindowProbe",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (TCP zero-window persist probe timer):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ZwpEvt { PeerRwnd(u32), Tick(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ZwpOut { Idle, Armed, SendProbe, GiveUp }
pub struct ZeroWindowProbe { pub rwnd: u32, pub next_probe_ms: u64, pub interval_ms: u64, pub max_interval_ms: u64, pub probes_sent: u32, pub max_probes: u32 }
```
Implement `pub fn step(&mut self, ev: ZwpEvt, now_ms: u64) -> ZwpOut`:
- `PeerRwnd(w)`: `rwnd = w`; if `w > 0`: `probes_sent = 0; interval_ms = interval_ms.min(max_interval_ms); return Idle`; else (`w == 0`): if `probes_sent == 0` { `next_probe_ms = now_ms.saturating_add(interval_ms);` } return `Armed`.
- `Tick(_)`: if `rwnd > 0`, return `Idle`. If `now_ms < next_probe_ms`, return `Armed`. If `probes_sent >= max_probes`, return `GiveUp`. Else `probes_sent += 1; interval_ms = (interval_ms.saturating_mul(2)).min(max_interval_ms); next_probe_ms = now_ms.saturating_add(interval_ms); return SendProbe`.
Output ONLY `pub fn step(&mut self, ev: ZwpEvt, now_ms: u64) -> ZwpOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ZwpEvt { PeerRwnd(u32), Tick(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum ZwpOut { Idle, Armed, SendProbe, GiveUp }
#[allow(dead_code)] pub struct ZeroWindowProbe { pub rwnd: u32, pub next_probe_ms: u64, pub interval_ms: u64, pub max_interval_ms: u64, pub probes_sent: u32, pub max_probes: u32 }",
        gold_fn: "pub fn step(&mut self, ev: ZwpEvt, now_ms: u64) -> ZwpOut {
    match ev {
        ZwpEvt::PeerRwnd(w) => {
            self.rwnd = w;
            if w > 0 {
                self.probes_sent = 0;
                self.interval_ms = self.interval_ms.min(self.max_interval_ms);
                ZwpOut::Idle
            } else {
                if self.probes_sent == 0 {
                    self.next_probe_ms = now_ms.saturating_add(self.interval_ms);
                }
                ZwpOut::Armed
            }
        }
        ZwpEvt::Tick(_) => {
            if self.rwnd > 0 {
                return ZwpOut::Idle;
            }
            if now_ms < self.next_probe_ms {
                return ZwpOut::Armed;
            }
            if self.probes_sent >= self.max_probes {
                return ZwpOut::GiveUp;
            }
            self.probes_sent += 1;
            self.interval_ms = self.interval_ms.saturating_mul(2).min(self.max_interval_ms);
            self.next_probe_ms = now_ms.saturating_add(self.interval_ms);
            ZwpOut::SendProbe
        }
    }
}",
        held_out_tests: "#[test] fn test_zero_window_probe() {
    let mut z = ZeroWindowProbe { rwnd: 100, next_probe_ms: 0, interval_ms: 50, max_interval_ms: 150, probes_sent: 0, max_probes: 2 };
    assert_eq!(z.step(ZwpEvt::PeerRwnd(0), 100), ZwpOut::Armed);
    assert_eq!(z.step(ZwpEvt::Tick(149), 149), ZwpOut::Armed);
    assert_eq!(z.step(ZwpEvt::Tick(150), 150), ZwpOut::SendProbe);
    assert_eq!(z.step(ZwpEvt::Tick(250), 250), ZwpOut::SendProbe);
    assert_eq!(z.step(ZwpEvt::Tick(400), 400), ZwpOut::GiveUp);
    assert_eq!(z.step(ZwpEvt::PeerRwnd(32), 401), ZwpOut::Idle);
}",
    },
];
