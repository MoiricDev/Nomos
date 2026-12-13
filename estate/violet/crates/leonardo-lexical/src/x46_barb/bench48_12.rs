//! Fresh Sans-I/O Bench-48 chunk 12 (Deterministic Verification & CRDT/Merkle: tasks 44..47).
#![forbid(unsafe_code)]

use crate::x45_study::sansio_swe::{SansIoSplit, SansIoTask};

pub const BENCH48_12: &[SansIoTask] = &[
    SansIoTask {
        task_id: "sansio-b48-44",
        split: SansIoSplit::Holdout,
        mechanism: "vector_clock_causal_order",
        struct_name: "VectorClockMerge",
        fn_name: "merge_and_compare",
        user_prompt: "Pure-Rust Sans-I/O task (3-node vector clock causal order + merge):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CausalOrder { Equal, Before, After, Concurrent }
pub struct VectorClockMerge { pub local: [u64; 3] }
```
Implement `pub fn merge_and_compare(&mut self, remote: [u64; 3]) -> CausalOrder`:
- Compare `local` vs `remote` BEFORE merging:
  - `all_le`: every `local[i] <= remote[i]`, `all_ge`: every `local[i] >= remote[i]`.
  - `(true, true) -> Equal`, `(true, false) -> Before` (`local` happened before `remote`), `(false, true) -> After`, `(false, false) -> Concurrent`.
- Then merge element-wise: `local[i] = local[i].max(remote[i])`.
Output ONLY `pub fn merge_and_compare(&mut self, remote: [u64; 3]) -> CausalOrder { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum CausalOrder { Equal, Before, After, Concurrent }
#[allow(dead_code)] pub struct VectorClockMerge { pub local: [u64; 3] }",
        gold_fn: "pub fn merge_and_compare(&mut self, remote: [u64; 3]) -> CausalOrder {
    let mut le = true;
    let mut ge = true;
    for i in 0..3 {
        if self.local[i] > remote[i] { le = false; }
        if self.local[i] < remote[i] { ge = false; }
    }
    let ord = match (le, ge) {
        (true, true) => CausalOrder::Equal,
        (true, false) => CausalOrder::Before,
        (false, true) => CausalOrder::After,
        (false, false) => CausalOrder::Concurrent,
    };
    for i in 0..3 {
        self.local[i] = self.local[i].max(remote[i]);
    }
    ord
}",
        held_out_tests: "#[test] fn test_vector_clock() {
    let mut v = VectorClockMerge { local: [1, 2, 0] };
    assert_eq!(v.merge_and_compare([1, 2, 0]), CausalOrder::Equal);
    assert_eq!(v.merge_and_compare([1, 3, 1]), CausalOrder::Before);
    assert_eq!(v.local, [1, 3, 1]);
    assert_eq!(v.merge_and_compare([2, 1, 1]), CausalOrder::Concurrent);
    assert_eq!(v.local, [2, 3, 1]);
    assert_eq!(v.merge_and_compare([1, 0, 0]), CausalOrder::After);
}",
    },
    SansIoTask {
        task_id: "sansio-b48-45",
        split: SansIoSplit::Holdout,
        mechanism: "keyed_generation_fence_map",
        struct_name: "GenerationFenceMap",
        fn_name: "verify_or_advance",
        user_prompt: "Pure-Rust Sans-I/O task (4-slot keyed monotonic generation fence):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FenceRes { Admitted(u64), StaleRejected(u64), BadSlot }
pub struct GenerationFenceMap { pub gens: [u64; 4] }
```
Implement `pub fn verify_or_advance(&mut self, slot: usize, req_gen: u64, advance: bool) -> FenceRes`:
- If `slot >= 4`, return `BadSlot`.
- If `req_gen < self.gens[slot]`, return `StaleRejected(self.gens[slot])`.
- If `advance`: if `req_gen > self.gens[slot]` { `self.gens[slot] = req_gen;` } else return `StaleRejected(self.gens[slot])` when `advance` requires strictly newer generation.
- Return `Admitted(self.gens[slot])`.
Output ONLY `pub fn verify_or_advance(&mut self, slot: usize, req_gen: u64, advance: bool) -> FenceRes { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum FenceRes { Admitted(u64), StaleRejected(u64), BadSlot }
#[allow(dead_code)] pub struct GenerationFenceMap { pub gens: [u64; 4] }",
        gold_fn: "pub fn verify_or_advance(&mut self, slot: usize, req_gen: u64, advance: bool) -> FenceRes {
    if slot >= 4 {
        return FenceRes::BadSlot;
    }
    let cur = self.gens[slot];
    if req_gen < cur {
        return FenceRes::StaleRejected(cur);
    }
    if advance {
        if req_gen <= cur {
            return FenceRes::StaleRejected(cur);
        }
        self.gens[slot] = req_gen;
    }
    FenceRes::Admitted(self.gens[slot])
}",
        held_out_tests: "#[test] fn test_gen_fence_map() {
    let mut m = GenerationFenceMap { gens: [1, 0, 0, 0] };
    assert_eq!(m.verify_or_advance(4, 1, false), FenceRes::BadSlot);
    assert_eq!(m.verify_or_advance(0, 1, false), FenceRes::Admitted(1));
    assert_eq!(m.verify_or_advance(0, 1, true), FenceRes::StaleRejected(1));
    assert_eq!(m.verify_or_advance(0, 3, true), FenceRes::Admitted(3));
    assert_eq!(m.verify_or_advance(0, 2, false), FenceRes::StaleRejected(3));
}",
    },
    SansIoTask {
        task_id: "sansio-b48-46",
        split: SansIoSplit::Holdout,
        mechanism: "gossip_digest_delta_mask",
        struct_name: "GossipDigestDelta",
        fn_name: "diff_masks",
        user_prompt: "Pure-Rust Sans-I/O task (4-shard gossip version digest sync planner):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SyncMasks { pub pull_mask: u8, pub push_mask: u8 }
pub struct GossipDigestDelta { pub local_ver: [u64; 4] }
```
Implement `pub fn diff_masks(&self, peer_ver: [u64; 4]) -> SyncMasks`:
- For shard `i` in `0..4`:
  - If `peer_ver[i] > self.local_ver[i]`, set bit `1u8 << i` in `pull_mask`.
  - If `self.local_ver[i] > peer_ver[i]`, set bit `1u8 << i` in `push_mask`.
- Return `SyncMasks { pull_mask, push_mask }`.
Output ONLY `pub fn diff_masks(&self, peer_ver: [u64; 4]) -> SyncMasks { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub struct SyncMasks { pub pull_mask: u8, pub push_mask: u8 }
#[allow(dead_code)] pub struct GossipDigestDelta { pub local_ver: [u64; 4] }",
        gold_fn: "pub fn diff_masks(&self, peer_ver: [u64; 4]) -> SyncMasks {
    let mut pull_mask = 0u8;
    let mut push_mask = 0u8;
    for i in 0..4 {
        if peer_ver[i] > self.local_ver[i] {
            pull_mask |= 1u8 << i;
        } else if self.local_ver[i] > peer_ver[i] {
            push_mask |= 1u8 << i;
        }
    }
    SyncMasks { pull_mask, push_mask }
}",
        held_out_tests: "#[test] fn test_gossip_digest() {
    let g = GossipDigestDelta { local_ver: [10, 5, 8, 2] };
    assert_eq!(g.diff_masks([10, 7, 4, 2]), SyncMasks { pull_mask: 0b0010, push_mask: 0b0100 });
}",
    },
    SansIoTask {
        task_id: "sansio-b48-47",
        split: SansIoSplit::Holdout,
        mechanism: "bounded_fuel_execution_meter",
        struct_name: "DeterministicSeedPool",
        fn_name: "charge",
        user_prompt: "Pure-Rust Sans-I/O task (deterministic step-fuel budget meter):
```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FuelVerdict { Proceed { rem_fuel: u64, step: u64 }, OutOfFuel }
pub struct DeterministicSeedPool { pub rem_fuel: u64, pub steps_taken: u64, pub exhausted: bool }
```
Implement `pub fn charge(&mut self, cost: u64) -> FuelVerdict`:
- If `self.exhausted || cost > self.rem_fuel`: `self.exhausted = true; return OutOfFuel;`.
- `self.rem_fuel -= cost; self.steps_taken += 1; Proceed { rem_fuel: self.rem_fuel, step: self.steps_taken }`.
Output ONLY `pub fn charge(&mut self, cost: u64) -> FuelVerdict { ... }`.",
        harness_preamble: "#[allow(dead_code)] #[derive(Clone, Copy, Debug, Eq, PartialEq)] pub enum FuelVerdict { Proceed { rem_fuel: u64, step: u64 }, OutOfFuel }
#[allow(dead_code)] pub struct DeterministicSeedPool { pub rem_fuel: u64, pub steps_taken: u64, pub exhausted: bool }",
        gold_fn: "pub fn charge(&mut self, cost: u64) -> FuelVerdict {
    if self.exhausted || cost > self.rem_fuel {
        self.exhausted = true;
        return FuelVerdict::OutOfFuel;
    }
    self.rem_fuel -= cost;
    self.steps_taken += 1;
    FuelVerdict::Proceed { rem_fuel: self.rem_fuel, step: self.steps_taken }
}",
        held_out_tests: "#[test] fn test_fuel_meter() {
    let mut p = DeterministicSeedPool { rem_fuel: 10, steps_taken: 0, exhausted: false };
    assert_eq!(p.charge(4), FuelVerdict::Proceed { rem_fuel: 6, step: 1 });
    assert_eq!(p.charge(7), FuelVerdict::OutOfFuel);
    assert_eq!(p.charge(1), FuelVerdict::OutOfFuel);
}",
    },
];
