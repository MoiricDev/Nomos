# Slice 10: Offload Application Driver and `nomos-ctl` CLI

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/10-offload-app-and-ctl`
- **Issue.** none

## Goal

Deliver the `nomos-app::offload` step-commit-RPC application driver and the `crates/bin/nomos-ctl` operator composition root supporting `profiles --json`, `budget`, `burst plan`, `audit`, and `mesh status` over `SqliteStore` and `nomos-substrate-linux`.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | | Untouched |
| Port | | Untouched |
| App | `crates/app/nomos-app/src/offload.rs`, `crates/app/nomos-app/src/lib.rs` | Add `plan_and_admit_launch`, `audit_scoped_resources`, and mock-ledger unit tests |
| Adapter | | Untouched |
| Bin | `crates/bin/nomos-ctl/{Cargo.toml,src/lib.rs,src/main.rs,tests/cli_smoke.rs}` | Add `nomos-ctl` CLI composition root and end-to-end SQLite smoke tests |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| K4 micro-USD budget gate (`evaluate_admission`, `worst_case_reservation_uusd`) | `crates/core/nomos-core/src/offload/budget.rs` | Budget admission and reservation calculation in `plan_and_admit_launch` |
| 9-state offload FSM (`step_offload`, `OffloadState`) | `crates/core/nomos-core/src/offload/fsm.rs` | Pure state transition and `OffloadEffect` generation |
| Deny-list and dual scope guard (`classify_resource`, `is_valid_job_id`) | `crates/core/nomos-core/src/offload/scope.rs` | Job validation and resource classification in `audit_scoped_resources` |
| Spot hardware profile table (`PROFILES`, `lookup_profile`) | `crates/core/nomos-core/src/offload/profiles.rs` | Profile lookup and JSON export in `nomos-ctl profiles --json` |
| Offload ledger and lease ports (`OffloadLedger`, `LeaseStore`) | `crates/ports/nomos-store/src/lib.rs` | Atomic commit-before-RPC persistence and active lease queries |
| Cloud substrate port (`ScopedCloudResource`, `CloudSubstrate`) | `crates/ports/nomos-cloud/src/spec.rs` | Scoped cloud resource representation for audit classification |
| Crash-safe SQLite WAL store (`SqliteStore`) | `crates/adapters/nomos-store-sqlite/src/lib.rs` | Concrete ledger and lease persistence in `nomos-ctl` |
| `CLOCK_BOOTTIME` sampling (`current_clock_stamp`) | `crates/adapters/nomos-substrate-linux/src/boot_clock.rs` | Suspend- and reboot-aware lease timestamps in `nomos-ctl burst plan` |
| Mesh ULA prefix (`MESH_ULA_CIDR`) | `crates/core/nomos-core/src/mesh/address.rs` | Control-plane ULA prefix reporting in `nomos-ctl mesh status` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Step-commit-RPC offload launch admission driver | `crates/app/nomos-app/src/offload.rs` | Duplicate commit-before-RPC orchestration in `crates/bin/` or `crates/adapters/` |
| Operator CLI composition root for offload, audit, and mesh status | `crates/bin/nomos-ctl/` | Separate operator offload CLIs in other `crates/bin/` crates |

## Oracle

- `crates/app/nomos-app/src/offload.rs` unit tests (mock `OffloadLedger`): regression tests verifying commit-before-RPC ordering, atomic failure halting (`ProvisionInstance` suppressed on ledger error), budget rejection halting, and 4-bucket resource classification.
- `crates/bin/nomos-ctl/tests/cli_smoke.rs`: end-to-end integration tests over a temporary `SqliteStore` verifying `profiles --json`, `budget --db`, `burst plan --db`, `audit --db`, and `mesh status`.

## Complexity

Let $|R|$ be the number of observed cloud resources passed to `audit_scoped_resources`, $|L|$ be the number of active leases in `SqliteStore`, and $|P| = 7$ be the compiled Spot profile table length.

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `nomos_app::offload::plan_and_admit_launch` | $O(\lvert P \rvert) = O(1)$ plus one `OffloadLedger` read and one atomic write | $O(1)$ | No | Proof (constant profile lookup, single `evaluate_admission`, single `step_offload`) |
| `nomos_app::offload::audit_scoped_resources` | $O(\lvert R \rvert \cdot \lvert N \rvert)$ | $O(\lvert R \rvert)$ | No | Proof (single pass over resources, $O(\lvert N \rvert)$ name classification per entry) |
| `nomos_ctl` command dispatch (`profiles`, `budget`, `burst plan`, `audit`, `mesh status`) | $O(\lvert P \rvert + \lvert L \rvert)$ | $O(\lvert L \rvert)$ | No | Proof (single pass over static profiles or active lease rows) |

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: specification`: `docs/adr/0027-nomos-ctl-and-offload-driver.md`.
- `Trust-Boundary: verifier`: workspace registration in `Cargo.toml`, `crates/bin/nomos-xtask/src/layers.rs`, `verification/trust-boundary.toml`, and `crates/bin/nomos-ctl/tests/cli_smoke.rs`.

## Deletes

- None.

## Depends On

- `stack/v0.3.0-alpha.1/08-offload-core-and-e1` (`nomos-core::offload`).
- `stack/v0.3.0-alpha.1/04-lease-and-sqlite-store` (`nomos-store::OffloadLedger`, `nomos-store-sqlite::SqliteStore`).
- `stack/v0.3.0-alpha.1/15-mesh-core-ula` (`nomos-core::mesh`).

## Unchecked

- Live GCP Compute Engine HTTP execution in `nomos-ctl burst` (planning and atomic ledger admission only in this slice; live RPC execution remains gated by operator credentials).
