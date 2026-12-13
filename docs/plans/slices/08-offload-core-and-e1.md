# Slice 08: Pure Offload Domain and Experiment E1 (`nomos-core::offload`)

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/08-offload-core-and-e1`
- **Issue.** none

## Goal

Deliver the pure `#![no_std]` offload domain (`nomos-core::offload`) covering the K4 integer micro-USD budget gate, 9-state lifecycle FSM with persisted teardown retry counter and lease staleness checks, 5-entry deny-list with dual scope classification, hardware-to-disk compatibility matrix, and `$0` Experiment E1 truth-table and `proptest` oracle.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-core/src/offload/{mod.rs,budget.rs,fsm.rs,scope.rs,profiles.rs}`, `crates/core/nomos-core/src/lib.rs`, `crates/core/nomos-core/tests/offload_e1_oracle.rs` | Add `offload` module and Experiment E1 oracle |
| Port | | Untouched |
| App | | Untouched |
| Adapter | | Untouched |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| State-machine decision envelope (`MachineDecision`, `Machine`) | `crates/core/nomos-core/src/machine.rs` | Returned by `step_offload` and implemented by `OffloadMachine` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| K4 micro-USD budget admission and reservation math | `crates/core/nomos-core/src/offload/budget.rs` | Duplicate micro-USD cap constants or floating-point cost formulas in `ports/`, `app/`, or `adapters/` |
| 9-state offload lifecycle FSM and lease staleness checks | `crates/core/nomos-core/src/offload/fsm.rs` | Duplicate FSM transition tables or retry counters in `app/` or `adapters/` |
| 5-entry deny-list and dual scope guard | `crates/core/nomos-core/src/offload/scope.rs` | Duplicate deny-lists or `offload-<job>` name validators elsewhere |
| Spot hardware profile table and worker spec validation | `crates/core/nomos-core/src/offload/profiles.rs` | Duplicate `C4*`/`N4*` Hyperdisk or `-lssd` compatibility rules elsewhere |

## Oracle

- `crates/core/nomos-core/tests/offload_e1_oracle.rs`:
  - Exhaustive $9 \times 15 = 135$ `(State, Event)` truth-table verification (specification oracle from ADR 0026).
  - `proptest` fuzzing over launch requests, preemptions, zonal stockouts, lid-closed `boottime_ns` suspends, reboots, `+30s` jitter, and teardown failures (invariant oracle from ADR 0026).

## Complexity

Let $|N|$ be the byte length of a resource name, $|Z| = 4$ be the zone fallback list length, and $|P| = 7$ be the compiled profile table length.

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `budget::reserve_secs`, `budget::buffered_rate_uusd_per_sec`, `budget::worst_case_reservation_uusd` | $O(1)$ | $O(1)$ | No | Proof (constant arithmetic over `u64` and `u128`) |
| `budget::evaluate_admission` | $O(1)$ | $O(1)$ | No | Proof (constant integer comparisons) |
| `fsm::transition` | $O(1)$ | $O(1)$ | No | Proof (single `match` over fixed $9 \times 15$ table) |
| `fsm::step_offload` | $O(\lvert Z \rvert) = O(1)$ | $O(1)$ | No | Proof (linear scan over 4-element zone array) |
| `scope::is_valid_offload_name`, `scope::classify_resource` | $O(\lvert N \rvert)$ | $O(1)$ | No | Proof (single pass over name bytes and 5-entry deny-list) |
| `profiles::lookup_profile`, `profiles::validate_worker_spec` | $O(\lvert P \rvert) = O(1)$ | $O(1)$ | No | Proof (scan over 7-entry static profile table) |

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: specification`: `docs/adr/0026-offload-domain-and-budget-gate.md`.
- `Trust-Boundary: verifier`: `crates/core/nomos-core/tests/offload_e1_oracle.rs`.

## Deletes

- None.

## Depends On

- `stack/v0.3.0-alpha.1/02-machine-and-driver` (`nomos-core::machine::MachineDecision`).

## Unchecked

- Port, application, adapter, and CLI wiring for `offload-port` (deferred to subsequent slices).
