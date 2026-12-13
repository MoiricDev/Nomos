# Slice 02: Shared Kernel K1 (`nomos-core::machine` and Unified Driver)

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/02-machine-and-driver`
- **Issue.** none

## Goal

Define the pure state-machine abstraction (`Machine` and `MachineDecision`) in `nomos-core` and eliminate the duplicated effect-execution and settle loops between `Cell` and `JournaledCell` in `nomos_app::driver`.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-core/src/machine.rs`, `crates/core/nomos-core/src/lib.rs` | Add `Machine` trait, `MachineDecision`, and unit tests |
| Port | | Untouched |
| App | `crates/app/nomos-app/src/driver.rs` | Extract shared effect-performer and settle helper for `Cell` and `JournaledCell` |
| Adapter | | Untouched |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Effect request and receipt types | `crates/core/nomos-core/src/effect.rs` | Dispatched by the shared effect-performer helper in `driver` |
| Kernel transition and replay (`step`, `replay`, `KernelSnapshot`, `Input`, `Event`) | `crates/app/nomos-app/src/kernel/` | Driven by `Cell` and `JournaledCell` |
| Event log and substrate ports (`EventLog`, `Observe`, `Mutate`) | `crates/ports/nomos-store/`, `crates/ports/nomos-substrate/` | Appends records and executes OS-boundary effects |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Pure state-machine trait and decision envelope (`Machine`, `MachineDecision`) | `crates/core/nomos-core/src/machine.rs` | Duplicate `Machine` traits or decision envelopes in other core or app crates |
| Shared driver effect-performer and settle loop | `crates/app/nomos-app/src/driver.rs` | Duplicate `EffectRequest` dispatch or `VecDeque` settle loops across driver types |

## Oracle

- `crates/core/nomos-core/src/machine.rs::tests`: inline unit tests verifying deterministic transitions and zero-effect decisions (regression tests).
- Existing `nomos-app` driver tests and semantic-mutant suite (`SM-TRANSITION-010`, `SM-STORE-004`) verifying append-before-effect ordering and full journal replay.

## Complexity

Let $|F|$ be the number of `EffectRequest` items in one `Decision`, $|I|$ be the total `Input` items processed until `settle` empties its queue, $|O|$ be the observations returned by one `Observe::observe` call, and $|R|$ be the receipts returned by one `Mutate::apply` call.

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `nomos_core::machine::Machine::step` | Trait contract | Trait contract | No | Concrete implementors declare bounds |
| `nomos_app::driver::perform_effects` | $O(\lvert F \rvert \cdot (\text{port} + \lvert O \rvert + \lvert R \rvert))$ | $O(\lvert F \rvert + \lvert O \rvert + \lvert R \rvert)$ | Yes | Proof (single loop over `effects`, one port call per effect) |
| `nomos_app::driver::settle_with` | $O(\lvert I \rvert \cdot \text{handle})$ | $O(\lvert I \rvert)$ | Yes | Proof (single `VecDeque` loop popping one `Input` per iteration) |
| `nomos_app::driver::Cell::handle` | $O(\text{step} + \lvert F \rvert \cdot (\text{port} + \lvert O \rvert + \lvert R \rvert))$ | $O(\text{snapshot} + \lvert F \rvert)$ | Yes | Preserved from base; delegates to `perform_effects` |
| `nomos_app::driver::JournaledCell::handle` | $O(\text{step} + \lvert F \rvert \cdot (\text{port} + \lvert O \rvert + \lvert R \rvert))$ | $O(\text{snapshot} + \lvert F \rvert)$ | Yes | Preserved from base; delegates to `perform_effects` |
| `nomos_app::driver::Cell::settle` | $O(\lvert I \rvert \cdot \text{handle})$ | $O(\lvert I \rvert)$ | Yes | Preserved from base; delegates to `settle_with` |
| `nomos_app::driver::JournaledCell::settle` | $O(\lvert I \rvert \cdot \text{handle})$ | $O(\lvert I \rvert)$ | Yes | Preserved from base; delegates to `settle_with` |

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: verifier` (if needed): update `tests/semantic-mutants/patches/SM-TRANSITION-010.diff` if refactoring `driver.rs` shifts its patch hunk.

## Deletes

- Duplicate `EffectRequest` dispatch and `VecDeque` settle loops in `Cell` and `JournaledCell` (`crates/app/nomos-app/src/driver.rs`, ~30 lines removed).

## Depends On

- `stack/v0.3.0-alpha.1/00-governance-and-toolchain`

## Unchecked

- Migration of `nomos_app::kernel::step` and future controllers onto `nomos_core::machine::Machine` (deferred to subsequent slices).
