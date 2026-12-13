//! Fresh Sans-I/O Bench-48 chunk 10 (Telemetry, Ring Buffers & Backpressure: tasks 36..39).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_10: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-36",
        split: SansIoSplit::Holdout,
        mechanism: "overrun_ring_cursor_gap",
        struct_name: "OverrunRingCursor",
        fn_name: "consume",
        user_prompt: "Pure-Rust Sans-I/O task (hot-ring overrun cursor & gap tracker):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CursorRead { Item(u64), Gap { missed: u64, resumed_at: u64 }, CaughtUp }
pub struct OverrunRingCursor { pub ring_head: u64, pub ring_cap: u64, pub reader_next: u64 }
```
Implement `pub fn consume(&mut self, produce_count: u64) -> CursorRead`:
- Advance `ring_head += produce_count`.
- Let `oldest = self.ring_head.saturating_sub(self.ring_cap)`.
- If `self.reader_next < oldest`: let `missed = oldest - self.reader_next`; `self.reader_next = oldest + 1`; return `Gap { missed, resumed_at: oldest }` (note: if `ring_cap == 0`, return `CaughtUp`).
- If `self.reader_next < self.ring_head`: let `seq = self.reader_next; self.reader_next += 1; Item(seq)`.
- Else `CaughtUp`.
Output ONLY `pub fn consume(&mut self, produce_count: u64) -> CursorRead { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CursorRead { Item(u64), Gap { missed: u64, resumed_at: u64 }, CaughtUp }
#[allow(dead_code)] pub struct OverrunRingCursor { pub ring_head: u64, pub ring_cap: u64, pub reader_next: u64 }",
        gold_fn: "pub fn consume(&mut self, produce_count: u64) -> CursorRead {
    self.ring_head = self.ring_head.saturating_add(produce_count);
    if self.ring_cap == 0 {
        return CursorRead::CaughtUp;
    }
    let oldest = self.ring_head.saturating_sub(self.ring_cap);
    if self.reader_next < oldest {
        let missed = oldest - self.reader_next;
        self.reader_next = oldest + 1;
        CursorRead::Gap { missed, resumed_at: oldest }
    } else if self.reader_next < self.ring_head {
        let seq = self.reader_next;
        self.reader_next += 1;
        CursorRead::Item(seq)
    } else {
        CursorRead::CaughtUp
    }
}",
        held_out_tests: "#[test] fn test_overrun_cursor() {
    let mut c = OverrunRingCursor { ring_head: 0, ring_cap: 4, reader_next: 0 };
    assert_eq!(c.consume(2), CursorRead::Item(0));
    assert_eq!(c.consume(0), CursorRead::Item(1));
    assert_eq!(c.consume(0), CursorRead::CaughtUp);
    assert_eq!(c.consume(10), CursorRead::Gap { missed: 6, resumed_at: 8 });
    assert_eq!(c.consume(0), CursorRead::Item(9));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-37",
        split: SansIoSplit::Holdout,
        mechanism: "watermark_retention_ladder",
        struct_name: "WatermarkJanitor",
        fn_name: "plan_tier",
        user_prompt: "Pure-Rust Sans-I/O task (progressive storage-cap retention planner):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JanitorPlan { Idle, LosslessCompact, RollupDdSketch, ColdDigest, EvictWithGap }
pub struct WatermarkJanitor { pub cap_bytes: u64 }
```
Implement `pub fn plan_tier(&self, used_bytes: u64, scratch_free_bytes: u64, need_scratch: u64) -> JanitorPlan`:
- Compute usage percentage `pct = (used_bytes.saturating_mul(100)) / self.cap_bytes.max(1)`.
- If `pct >= 95`: return `EvictWithGap`.
- If `pct >= 90`: return `ColdDigest`.
- If `pct >= 80`: return `RollupDdSketch`.
- If `pct >= 70 && scratch_free_bytes >= need_scratch`: return `LosslessCompact`.
- Else if `pct >= 70`: return `RollupDdSketch` (fallback when scratch is tight).
- Else `Idle`.
Output ONLY `pub fn plan_tier(&self, used_bytes: u64, scratch_free_bytes: u64, need_scratch: u64) -> JanitorPlan { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum JanitorPlan { Idle, LosslessCompact, RollupDdSketch, ColdDigest, EvictWithGap }
#[allow(dead_code)] pub struct WatermarkJanitor { pub cap_bytes: u64 }",
        gold_fn: "pub fn plan_tier(&self, used_bytes: u64, scratch_free_bytes: u64, need_scratch: u64) -> JanitorPlan {
    let pct = used_bytes.saturating_mul(100) / self.cap_bytes.max(1);
    if pct >= 95 {
        JanitorPlan::EvictWithGap
    } else if pct >= 90 {
        JanitorPlan::ColdDigest
    } else if pct >= 80 {
        JanitorPlan::RollupDdSketch
    } else if pct >= 70 {
        if scratch_free_bytes >= need_scratch {
            JanitorPlan::LosslessCompact
        } else {
            JanitorPlan::RollupDdSketch
        }
    } else {
        JanitorPlan::Idle
    }
}",
        held_out_tests: "#[test] fn test_watermark_janitor() {
    let j = WatermarkJanitor { cap_bytes: 1000 };
    assert_eq!(j.plan_tier(699, 500, 100), JanitorPlan::Idle);
    assert_eq!(j.plan_tier(700, 100, 100), JanitorPlan::LosslessCompact);
    assert_eq!(j.plan_tier(700, 99, 100), JanitorPlan::RollupDdSketch);
    assert_eq!(j.plan_tier(850, 500, 100), JanitorPlan::RollupDdSketch);
    assert_eq!(j.plan_tier(900, 500, 100), JanitorPlan::ColdDigest);
    assert_eq!(j.plan_tier(950, 500, 100), JanitorPlan::EvictWithGap);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-38",
        split: SansIoSplit::Holdout,
        mechanism: "span_stack_hierarchy_validator",
        struct_name: "SpanHierarchyCheck",
        fn_name: "feed",
        user_prompt: "Pure-Rust Sans-I/O task (bounded trace parent-span LIFO stack checker):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpanEvt { Begin { span_id: u64, parent_id: Option<u64> }, End { span_id: u64 } }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpanCheck { OkDepth(usize), BadParent, BadClose, StackOverflow }
pub struct SpanHierarchyCheck { pub stack: [u64; 8], pub depth: usize }
```
Implement `pub fn feed(&mut self, ev: SpanEvt) -> SpanCheck`:
- `Begin { span_id, parent_id }`: expected parent is `if depth == 0 { None } else { Some(stack[depth - 1]) }`; if `parent_id != expected`, return `BadParent`. If `depth >= 8`, return `StackOverflow`. Else push `stack[depth] = span_id; depth += 1; OkDepth(depth)`.
- `End { span_id }`: if `depth == 0 || stack[depth - 1] != span_id`, return `BadClose`; else `depth -= 1; OkDepth(depth)`.
Output ONLY `pub fn feed(&mut self, ev: SpanEvt) -> SpanCheck { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum SpanEvt { Begin { span_id: u64, parent_id: Option<u64> }, End { span_id: u64 } }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum SpanCheck { OkDepth(usize), BadParent, BadClose, StackOverflow }
#[allow(dead_code)] pub struct SpanHierarchyCheck { pub stack: [u64; 8], pub depth: usize }",
        gold_fn: "pub fn feed(&mut self, ev: SpanEvt) -> SpanCheck {
    match ev {
        SpanEvt::Begin { span_id, parent_id } => {
            let expected = if self.depth == 0 { None } else { Some(self.stack[self.depth - 1]) };
            if parent_id != expected {
                return SpanCheck::BadParent;
            }
            if self.depth >= 8 {
                return SpanCheck::StackOverflow;
            }
            self.stack[self.depth] = span_id;
            self.depth += 1;
            SpanCheck::OkDepth(self.depth)
        }
        SpanEvt::End { span_id } => {
            if self.depth == 0 || self.stack[self.depth - 1] != span_id {
                return SpanCheck::BadClose;
            }
            self.depth -= 1;
            SpanCheck::OkDepth(self.depth)
        }
    }
}",
        held_out_tests: "#[test] fn test_span_hierarchy() {
    let mut s = SpanHierarchyCheck { stack: [0; 8], depth: 0 };
    assert_eq!(s.feed(SpanEvt::Begin { span_id: 1, parent_id: Some(9) }), SpanCheck::BadParent);
    assert_eq!(s.feed(SpanEvt::Begin { span_id: 1, parent_id: None }), SpanCheck::OkDepth(1));
    assert_eq!(s.feed(SpanEvt::Begin { span_id: 2, parent_id: Some(1) }), SpanCheck::OkDepth(2));
    assert_eq!(s.feed(SpanEvt::End { span_id: 1 }), SpanCheck::BadClose);
    assert_eq!(s.feed(SpanEvt::End { span_id: 2 }), SpanCheck::OkDepth(1));
    assert_eq!(s.feed(SpanEvt::End { span_id: 1 }), SpanCheck::OkDepth(0));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-39",
        split: SansIoSplit::Holdout,
        mechanism: "log2_histogram_quantiles",
        struct_name: "HistogramBucketFsm",
        fn_name: "record_and_p95_bucket",
        user_prompt: "Pure-Rust Sans-I/O task (8-bucket log2 latency histogram & p95 upper bucket):
```rust
pub struct HistogramBucketFsm { pub buckets: [u64; 8], pub total: u64 }
```
Implement `pub fn record_and_p95_bucket(&mut self, val: u64) -> usize`:
- Map `val` to bucket `b`: if `val == 0` -> `0`, else `((63 - val.leading_zeros()) as usize).min(7)`.
- Increment `buckets[b] += 1; total += 1;`.
- Target rank `need = (total * 95).div_ceil(100)`. Sum `buckets[0..=i]` until `acc >= need`, returning `i`.
Output ONLY `pub fn record_and_p95_bucket(&mut self, val: u64) -> usize { ... }`.",
        harness_preamble: "#[allow(dead_code)] pub struct HistogramBucketFsm { pub buckets: [u64; 8], pub total: u64 }",
        gold_fn: "pub fn record_and_p95_bucket(&mut self, val: u64) -> usize {
    let b = if val == 0 { 0 } else { ((63 - val.leading_zeros()) as usize).min(7) };
    self.buckets[b] += 1;
    self.total += 1;
    let need = (self.total * 95).div_ceil(100);
    let mut acc = 0u64;
    for (i, &c) in self.buckets.iter().enumerate() {
        acc += c;
        if acc >= need {
            return i;
        }
    }
    7
}",
        held_out_tests: "#[test] fn test_histogram_bucket() {
    let mut h = HistogramBucketFsm { buckets: [0; 8], total: 0 };
    for _ in 0..19 { assert_eq!(h.record_and_p95_bucket(1), 0); }
    assert_eq!(h.record_and_p95_bucket(16), 0);
    assert_eq!(h.record_and_p95_bucket(16), 4);
    for _ in 0..18 { assert_eq!(h.record_and_p95_bucket(1), 4); }
    assert_eq!(h.record_and_p95_bucket(1), 0);
}",
    },
];
