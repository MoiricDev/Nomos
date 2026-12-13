//! Fresh Sans-I/O Bench-48 chunk 06 (Storage WAL, Compaction & Checkpoints: tasks 20..23).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_06: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-20",
        split: SansIoSplit::Holdout,
        mechanism: "wal_segment_rotation_planner",
        struct_name: "WalSegmentPlanner",
        fn_name: "append_record",
        user_prompt: "Pure-Rust Sans-I/O task (WAL segment rotation & sealed count planner):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WalOut { Appended { seg_id: u64, offset: u64 }, RotateAndWrite { sealed_seg: u64, new_seg: u64 }, RecordTooBig }
pub struct WalSegmentPlanner { pub active_seg: u64, pub active_bytes: u64, pub seg_limit_bytes: u64, pub sealed_count: u64 }
```
Implement `pub fn append_record(&mut self, rec_bytes: u64) -> WalOut`:
- If `rec_bytes > self.seg_limit_bytes`, return `RecordTooBig`.
- If `self.active_bytes > 0 && self.active_bytes.saturating_add(rec_bytes) > self.seg_limit_bytes`:
  `let sealed_seg = self.active_seg; self.sealed_count += 1; self.active_seg += 1; self.active_bytes = rec_bytes; return RotateAndWrite { sealed_seg, new_seg: self.active_seg };`.
- Else: `let offset = self.active_bytes; self.active_bytes += rec_bytes; Appended { seg_id: self.active_seg, offset }`.
Output ONLY `pub fn append_record(&mut self, rec_bytes: u64) -> WalOut { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum WalOut { Appended { seg_id: u64, offset: u64 }, RotateAndWrite { sealed_seg: u64, new_seg: u64 }, RecordTooBig }
#[allow(dead_code)] pub struct WalSegmentPlanner { pub active_seg: u64, pub active_bytes: u64, pub seg_limit_bytes: u64, pub sealed_count: u64 }",
        gold_fn: "pub fn append_record(&mut self, rec_bytes: u64) -> WalOut {
    if rec_bytes > self.seg_limit_bytes {
        return WalOut::RecordTooBig;
    }
    if self.active_bytes > 0 && self.active_bytes.saturating_add(rec_bytes) > self.seg_limit_bytes {
        let sealed_seg = self.active_seg;
        self.sealed_count += 1;
        self.active_seg += 1;
        self.active_bytes = rec_bytes;
        WalOut::RotateAndWrite { sealed_seg, new_seg: self.active_seg }
    } else {
        let offset = self.active_bytes;
        self.active_bytes += rec_bytes;
        WalOut::Appended { seg_id: self.active_seg, offset }
    }
}",
        held_out_tests: "#[test] fn test_wal_planner() {
    let mut w = WalSegmentPlanner { active_seg: 1, active_bytes: 0, seg_limit_bytes: 100, sealed_count: 0 };
    assert_eq!(w.append_record(60), WalOut::Appended { seg_id: 1, offset: 0 });
    assert_eq!(w.append_record(40), WalOut::Appended { seg_id: 1, offset: 60 });
    assert_eq!(w.append_record(10), WalOut::RotateAndWrite { sealed_seg: 1, new_seg: 2 });
    assert_eq!(w.sealed_count, 1);
    assert_eq!(w.append_record(101), WalOut::RecordTooBig);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-21",
        split: SansIoSplit::Holdout,
        mechanism: "snapshot_pin_reclaim_floor",
        struct_name: "SnapshotWatermark",
        fn_name: "reclaim_floor",
        user_prompt: "Pure-Rust Sans-I/O task (pinned-snapshot WAL reclaim floor):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapEvt { Pin(u64), Unpin(u64), AdvanceLatest(u64) }
pub struct SnapshotWatermark { pub latest_seq: u64, pub pinned_seqs: [Option<u64>; 4] }
```
Implement `pub fn reclaim_floor(&mut self, ev: SnapEvt) -> u64`:
- `AdvanceLatest(s)`: `latest_seq = latest_seq.max(s)`.
- `Pin(s)`: if not already in `pinned_seqs`, put in first `None` slot.
- `Unpin(s)`: clear matching `Some(s)` slots to `None`.
- Return `pinned_seqs.iter().flatten().copied().min().unwrap_or(self.latest_seq).min(self.latest_seq)`.
Output ONLY `pub fn reclaim_floor(&mut self, ev: SnapEvt) -> u64 { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum SnapEvt { Pin(u64), Unpin(u64), AdvanceLatest(u64) }
#[allow(dead_code)] pub struct SnapshotWatermark { pub latest_seq: u64, pub pinned_seqs: [Option<u64>; 4] }",
        gold_fn: "pub fn reclaim_floor(&mut self, ev: SnapEvt) -> u64 {
    match ev {
        SnapEvt::AdvanceLatest(s) => self.latest_seq = self.latest_seq.max(s),
        SnapEvt::Pin(s) => {
            if !self.pinned_seqs.contains(&Some(s))
                && let Some(slot) = self.pinned_seqs.iter_mut().find(|x| x.is_none())
            {
                *slot = Some(s);
            }
        }
        SnapEvt::Unpin(s) => {
            for slot in &mut self.pinned_seqs {
                if *slot == Some(s) {
                    *slot = None;
                }
            }
        }
    }
    self.pinned_seqs.iter().flatten().copied().min().unwrap_or(self.latest_seq).min(self.latest_seq)
}",
        held_out_tests: "#[test] fn test_snapshot_watermark() {
    let mut w = SnapshotWatermark { latest_seq: 50, pinned_seqs: [None; 4] };
    assert_eq!(w.reclaim_floor(SnapEvt::AdvanceLatest(60)), 60);
    assert_eq!(w.reclaim_floor(SnapEvt::Pin(25)), 25);
    assert_eq!(w.reclaim_floor(SnapEvt::Pin(40)), 25);
    assert_eq!(w.reclaim_floor(SnapEvt::Unpin(25)), 40);
    assert_eq!(w.reclaim_floor(SnapEvt::Unpin(40)), 60);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-22",
        split: SansIoSplit::Holdout,
        mechanism: "group_commit_fsync_barrier",
        struct_name: "WriteAheadBatcher",
        fn_name: "step",
        user_prompt: "Pure-Rust Sans-I/O task (group-commit WAL fsync barrier):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GroupEvt { Enqueue(u64), StartFsync, FinishFsync }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GroupRes { Queued, FsyncTarget(u64), CommittedThrough(u64), BusyOrIdle }
pub struct WriteAheadBatcher { pub max_queued_seq: u64, pub inflight_seq: Option<u64>, pub durable_seq: u64 }
```
Implement `pub fn step(&mut self, ev: GroupEvt) -> GroupRes`:
- `Enqueue(s)`: `max_queued_seq = max_queued_seq.max(s); Queued`.
- `StartFsync`: if `inflight_seq.is_none() && max_queued_seq > durable_seq` { `inflight_seq = Some(max_queued_seq); FsyncTarget(max_queued_seq)` } else `BusyOrIdle`.
- `FinishFsync`: if `let Some(s) = inflight_seq.take()` { `durable_seq = durable_seq.max(s); CommittedThrough(durable_seq)` } else `BusyOrIdle`.
Output ONLY `pub fn step(&mut self, ev: GroupEvt) -> GroupRes { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum GroupEvt { Enqueue(u64), StartFsync, FinishFsync }
#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum GroupRes { Queued, FsyncTarget(u64), CommittedThrough(u64), BusyOrIdle }
#[allow(dead_code)] pub struct WriteAheadBatcher { pub max_queued_seq: u64, pub inflight_seq: Option<u64>, pub durable_seq: u64 }",
        gold_fn: "pub fn step(&mut self, ev: GroupEvt) -> GroupRes {
    match ev {
        GroupEvt::Enqueue(s) => {
            self.max_queued_seq = self.max_queued_seq.max(s);
            GroupRes::Queued
        }
        GroupEvt::StartFsync => {
            if self.inflight_seq.is_none() && self.max_queued_seq > self.durable_seq {
                self.inflight_seq = Some(self.max_queued_seq);
                GroupRes::FsyncTarget(self.max_queued_seq)
            } else {
                GroupRes::BusyOrIdle
            }
        }
        GroupEvt::FinishFsync => {
            if let Some(s) = self.inflight_seq.take() {
                self.durable_seq = self.durable_seq.max(s);
                GroupRes::CommittedThrough(self.durable_seq)
            } else {
                GroupRes::BusyOrIdle
            }
        }
    }
}",
        held_out_tests: "#[test] fn test_write_ahead_batcher() {
    let mut g = WriteAheadBatcher { max_queued_seq: 0, inflight_seq: None, durable_seq: 0 };
    assert_eq!(g.step(GroupEvt::StartFsync), GroupRes::BusyOrIdle);
    assert_eq!(g.step(GroupEvt::Enqueue(12)), GroupRes::Queued);
    assert_eq!(g.step(GroupEvt::StartFsync), GroupRes::FsyncTarget(12));
    assert_eq!(g.step(GroupEvt::Enqueue(15)), GroupRes::Queued);
    assert_eq!(g.step(GroupEvt::StartFsync), GroupRes::BusyOrIdle);
    assert_eq!(g.step(GroupEvt::FinishFsync), GroupRes::CommittedThrough(12));
    assert_eq!(g.step(GroupEvt::StartFsync), GroupRes::FsyncTarget(15));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-23",
        split: SansIoSplit::Holdout,
        mechanism: "mvcc_tombstone_gc_gate",
        struct_name: "TombstoneGcGate",
        fn_name: "can_drop",
        user_prompt: "Pure-Rust Sans-I/O task (bitemporal/MVCC tombstone GC horizon gate):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GcVerdict { Reclaim, RetainActiveReader, RetainBottommostOnly, RetainUncommitted }
pub struct TombstoneGcGate { pub min_active_read_tx: u64, pub retention_window: u64, pub current_tx: u64, pub is_bottommost_level: bool }
```
Implement `pub fn can_drop(&self, del_tx: u64, committed: bool) -> GcVerdict`:
- If `!committed`, return `RetainUncommitted`.
- If `!self.is_bottommost_level`, return `RetainBottommostOnly`.
- Let `safe_horizon = self.min_active_read_tx.min(self.current_tx.saturating_sub(self.retention_window))`.
- If `del_tx <= safe_horizon`, return `Reclaim` else `RetainActiveReader`.
Output ONLY `pub fn can_drop(&self, del_tx: u64, committed: bool) -> GcVerdict { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum GcVerdict { Reclaim, RetainActiveReader, RetainBottommostOnly, RetainUncommitted }
#[allow(dead_code)] pub struct TombstoneGcGate { pub min_active_read_tx: u64, pub retention_window: u64, pub current_tx: u64, pub is_bottommost_level: bool }",
        gold_fn: "pub fn can_drop(&self, del_tx: u64, committed: bool) -> GcVerdict {
    if !committed {
        return GcVerdict::RetainUncommitted;
    }
    if !self.is_bottommost_level {
        return GcVerdict::RetainBottommostOnly;
    }
    let safe_horizon = self.min_active_read_tx.min(self.current_tx.saturating_sub(self.retention_window));
    if del_tx <= safe_horizon {
        GcVerdict::Reclaim
    } else {
        GcVerdict::RetainActiveReader
    }
}",
        held_out_tests: "#[test] fn test_tombstone_gc() {
    let g = TombstoneGcGate { min_active_read_tx: 80, retention_window: 30, current_tx: 100, is_bottommost_level: true };
    assert_eq!(g.can_drop(50, false), GcVerdict::RetainUncommitted);
    assert_eq!(g.can_drop(70, true), GcVerdict::Reclaim);
    assert_eq!(g.can_drop(71, true), GcVerdict::RetainActiveReader);
    let g2 = TombstoneGcGate { is_bottommost_level: false, ..g };
    assert_eq!(g2.can_drop(10, true), GcVerdict::RetainBottommostOnly);
}",
    },
];
