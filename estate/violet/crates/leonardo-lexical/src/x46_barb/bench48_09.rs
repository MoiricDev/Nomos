//! Fresh Sans-I/O Bench-48 chunk 09 (Caching & Eviction: tasks 32..35).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_09: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-32",
        split: SansIoSplit::Holdout,
        mechanism: "second_chance_clock_cache",
        struct_name: "ClockCacheSlot",
        fn_name: "access",
        user_prompt: "Pure-Rust Sans-I/O task (8-slot second-chance clock replacement):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CacheStep { Hit(usize), Installed { slot: usize, evicted: Option<u64> } }
pub struct ClockCacheSlot { pub keys: [Option<u64>; 8], pub ref_bits: u8, pub hand: usize }
```
Implement `pub fn access(&mut self, key: u64) -> CacheStep`:
- If `key` is already in `keys[i]`: set `ref_bits |= 1u8 << i` and return `Hit(i)`.
- Otherwise advance `hand` in a loop: let `i = hand; hand = (hand + 1) % 8;`; if `keys[i].is_none()` or `(ref_bits & (1u8 << i)) == 0`: let `ev = keys[i]; keys[i] = Some(key); ref_bits |= 1u8 << i; return Installed { slot: i, evicted: ev };`; else clear `ref_bits &= !(1u8 << i)`.
Output ONLY `pub fn access(&mut self, key: u64) -> CacheStep { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CacheStep { Hit(usize), Installed { slot: usize, evicted: Option<u64> } }
#[allow(dead_code)] pub struct ClockCacheSlot { pub keys: [Option<u64>; 8], pub ref_bits: u8, pub hand: usize }",
        gold_fn: "pub fn access(&mut self, key: u64) -> CacheStep {
    for (i, slot) in self.keys.iter().enumerate() {
        if *slot == Some(key) {
            self.ref_bits |= 1u8 << i;
            return CacheStep::Hit(i);
        }
    }
    loop {
        let i = self.hand;
        self.hand = (self.hand + 1) % 8;
        let bit = 1u8 << i;
        if self.keys[i].is_none() || (self.ref_bits & bit) == 0 {
            let evicted = self.keys[i];
            self.keys[i] = Some(key);
            self.ref_bits |= bit;
            return CacheStep::Installed { slot: i, evicted };
        }
        self.ref_bits &= !bit;
    }
}",
        held_out_tests: "#[test] fn test_clock_cache() {
    let mut c = ClockCacheSlot { keys: [None; 8], ref_bits: 0, hand: 0 };
    for k in 0..8 { assert_eq!(c.access(k), CacheStep::Installed { slot: k as usize, evicted: None }); }
    assert_eq!(c.access(0), CacheStep::Hit(0));
    assert_eq!(c.access(99), CacheStep::Installed { slot: 0, evicted: Some(0) });
}",
    },
    SansIoTask {
        task_id: "sansio-b48-33",
        split: SansIoSplit::Holdout,
        mechanism: "stale_while_revalidate_ttl",
        struct_name: "TtlEntryState",
        fn_name: "probe",
        user_prompt: "Pure-Rust Sans-I/O task (stale-while-revalidate TTL cache state):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TtlStatus { Fresh, StaleServeAndRefresh, ExpiredMiss }
pub struct TtlEntryState { pub inserted_at: u64, pub fresh_ttl: u64, pub swr_window: u64, pub refreshing: bool }
```
Implement `pub fn probe(&mut self, now: u64) -> TtlStatus`:
- Let `age = now.saturating_sub(self.inserted_at)`.
- If `age < self.fresh_ttl`, return `Fresh`.
- If `age < self.fresh_ttl.saturating_add(self.swr_window)`: set `let need = !self.refreshing; self.refreshing = true;` — return `StaleServeAndRefresh` if `need`, wait: always return `StaleServeAndRefresh` while setting `refreshing = true`? Let's make it exact: if `age < fresh_ttl + swr_window` { `self.refreshing = true; return StaleServeAndRefresh;` }.
- Else `ExpiredMiss`.
Output ONLY `pub fn probe(&mut self, now: u64) -> TtlStatus { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum TtlStatus { Fresh, StaleServeAndRefresh, ExpiredMiss }
#[allow(dead_code)] pub struct TtlEntryState { pub inserted_at: u64, pub fresh_ttl: u64, pub swr_window: u64, pub refreshing: bool }",
        gold_fn: "pub fn probe(&mut self, now: u64) -> TtlStatus {
    let age = now.saturating_sub(self.inserted_at);
    if age < self.fresh_ttl {
        TtlStatus::Fresh
    } else if age < self.fresh_ttl.saturating_add(self.swr_window) {
        self.refreshing = true;
        TtlStatus::StaleServeAndRefresh
    } else {
        TtlStatus::ExpiredMiss
    }
}",
        held_out_tests: "#[test] fn test_ttl_entry() {
    let mut e = TtlEntryState { inserted_at: 100, fresh_ttl: 50, swr_window: 30, refreshing: false };
    assert_eq!(e.probe(149), TtlStatus::Fresh);
    assert!(!e.refreshing);
    assert_eq!(e.probe(150), TtlStatus::StaleServeAndRefresh);
    assert!(e.refreshing);
    assert_eq!(e.probe(180), TtlStatus::ExpiredMiss);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-34",
        split: SansIoSplit::Holdout,
        mechanism: "negative_lookup_backoff_cache",
        struct_name: "NegativeCacheFilter",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (bounded negative-lookup backoff cache):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NegQuery { Check(u64), RecordNotFound(u64), RecordFound }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NegRes { CacheNegHit, MustQueryUpstream }
pub struct NegativeCacheFilter { pub neg_until: u64, pub cur_ttl: u64, pub base_ttl: u64, pub max_ttl: u64, pub active: bool }
```
Implement `pub fn step(&mut self, q: NegQuery) -> NegRes`:
- `RecordFound`: `active = false; cur_ttl = base_ttl; neg_until = 0; MustQueryUpstream`.
- `RecordNotFound(now)`: `let ttl = if active { (cur_ttl.saturating_mul(2)).min(max_ttl) } else { base_ttl.min(max_ttl) }; cur_ttl = ttl; active = true; neg_until = now.saturating_add(ttl); CacheNegHit`.
- `Check(now)`: if `active && now < neg_until` { `CacheNegHit` } else { `MustQueryUpstream` }.
Output ONLY `pub fn step(&mut self, q: NegQuery) -> NegRes { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum NegQuery { Check(u64), RecordNotFound(u64), RecordFound }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum NegRes { CacheNegHit, MustQueryUpstream }
#[allow(dead_code)] pub struct NegativeCacheFilter { pub neg_until: u64, pub cur_ttl: u64, pub base_ttl: u64, pub max_ttl: u64, pub active: bool }",
        gold_fn: "pub fn step(&mut self, q: NegQuery) -> NegRes {
    match q {
        NegQuery::RecordFound => {
            self.active = false;
            self.cur_ttl = self.base_ttl;
            self.neg_until = 0;
            NegRes::MustQueryUpstream
        }
        NegQuery::RecordNotFound(now) => {
            let ttl = if self.active {
                self.cur_ttl.saturating_mul(2).min(self.max_ttl)
            } else {
                self.base_ttl.min(self.max_ttl)
            };
            self.cur_ttl = ttl;
            self.active = true;
            self.neg_until = now.saturating_add(ttl);
            NegRes::CacheNegHit
        }
        NegQuery::Check(now) => {
            if self.active && now < self.neg_until {
                NegRes::CacheNegHit
            } else {
                NegRes::MustQueryUpstream
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_negative_cache() {
    let mut n = NegativeCacheFilter { neg_until: 0, cur_ttl: 0, base_ttl: 10, max_ttl: 25, active: false };
    assert_eq!(n.step(NegQuery::Check(5)), NegRes::MustQueryUpstream);
    assert_eq!(n.step(NegQuery::RecordNotFound(5)), NegRes::CacheNegHit);
    assert_eq!(n.step(NegQuery::Check(14)), NegRes::CacheNegHit);
    assert_eq!(n.step(NegQuery::Check(15)), NegRes::MustQueryUpstream);
    assert_eq!(n.step(NegQuery::RecordNotFound(15)), NegRes::CacheNegHit);
    assert_eq!(n.neg_until, 35);
    assert_eq!(n.step(NegQuery::RecordFound), NegRes::MustQueryUpstream);
    assert_eq!(n.step(NegQuery::Check(20)), NegRes::MustQueryUpstream);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-35",
        split: SansIoSplit::Holdout,
        mechanism: "write_coalesce_generation",
        struct_name: "WriteThroughCoalescer",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (dirty-generation write coalescer FSM):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoalEvt { DirtyWrite, BeginFlush, EndFlush(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoalOut { MarkedDirty(u64), FlushGen(u64), Clean, NeedReflush }
pub struct WriteThroughCoalescer { pub dirty_gen: u64, pub flushed_gen: u64, pub flushing_gen: Option<u64> }
```
Implement `pub fn step(&mut self, ev: CoalEvt) -> CoalOut`:
- `DirtyWrite`: `dirty_gen += 1; MarkedDirty(dirty_gen)`.
- `BeginFlush`: if `flushing_gen.is_none() && dirty_gen > flushed_gen` { `flushing_gen = Some(dirty_gen); FlushGen(dirty_gen)` } else `Clean`.
- `EndFlush(g)`: `flushing_gen = None; flushed_gen = flushed_gen.max(g);`; if `dirty_gen > flushed_gen` `NeedReflush` else `Clean`.
Output ONLY `pub fn step(&mut self, ev: CoalEvt) -> CoalOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CoalEvt { DirtyWrite, BeginFlush, EndFlush(u64) }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CoalOut { MarkedDirty(u64), FlushGen(u64), Clean, NeedReflush }
#[allow(dead_code)] pub struct WriteThroughCoalescer { pub dirty_gen: u64, pub flushed_gen: u64, pub flushing_gen: Option<u64> }",
        gold_fn: "pub fn step(&mut self, ev: CoalEvt) -> CoalOut {
    match ev {
        CoalEvt::DirtyWrite => {
            self.dirty_gen += 1;
            CoalOut::MarkedDirty(self.dirty_gen)
        }
        CoalEvt::BeginFlush => {
            if self.flushing_gen.is_none() && self.dirty_gen > self.flushed_gen {
                self.flushing_gen = Some(self.dirty_gen);
                CoalOut::FlushGen(self.dirty_gen)
            } else {
                CoalOut::Clean
            }
        }
        CoalEvt::EndFlush(g) => {
            self.flushing_gen = None;
            self.flushed_gen = self.flushed_gen.max(g);
            if self.dirty_gen > self.flushed_gen {
                CoalOut::NeedReflush
            } else {
                CoalOut::Clean
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_write_coalescer() {
    let mut w = WriteThroughCoalescer { dirty_gen: 0, flushed_gen: 0, flushing_gen: None };
    assert_eq!(w.step(CoalEvt::DirtyWrite), CoalOut::MarkedDirty(1));
    assert_eq!(w.step(CoalEvt::BeginFlush), CoalOut::FlushGen(1));
    assert_eq!(w.step(CoalEvt::DirtyWrite), CoalOut::MarkedDirty(2));
    assert_eq!(w.step(CoalEvt::EndFlush(1)), CoalOut::NeedReflush);
    assert_eq!(w.step(CoalEvt::BeginFlush), CoalOut::FlushGen(2));
    assert_eq!(w.step(CoalEvt::EndFlush(2)), CoalOut::Clean);
}",
    },
];
