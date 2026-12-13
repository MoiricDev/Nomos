# ADR 0027: Offload Application Driver and `nomos-ctl` Composition Root

- **Status.** Accepted
- **Date.** 2026-12-12

## Context

[ADR 0026](0026-offload-domain-and-budget-gate.md) established the pure `#![no_std]` offload domain in `nomos-core::offload`, and [ADR 0023](0023-leases-and-sqlite-ledger.md) established `OffloadLedger`, `LeaseStore`, and `SqliteStore` for durable micro-USD accounting and suspend-safe leases.
Without an application-layer driver in `nomos-app` and an operator CLI in `crates/bin/nomos-ctl`, skills and operators cannot inspect the compiled Spot profile table or query live micro-USD budget headroom.
They also cannot admit burst launches atomically before external cloud RPCs or audit scoped cloud resources and mesh status from a single binary.

## Decision

### 1. Add `nomos-app::offload`

`crates/app/nomos-app/src/offload.rs` owns the pure application-layer offload driver over `nomos_core::offload`, `nomos_store::OffloadLedger`, and `nomos_cloud::CloudSubstrate`:

- **`plan_and_admit_launch`:** Validates the requested Spot profile (`lookup_profile`) and job identifier (`is_valid_job_id`), computes the worst-case micro-USD reservation (`worst_case_reservation_uusd`), and reads the current `BudgetSnapshot` from `OffloadLedger`.
  It evaluates K4 budget admission (`evaluate_admission`) and, when admitted, steps `step_offload` from `Init` with `Event::BudgetAdmitted` and persists the resulting `OffloadTransition` atomically via `OffloadLedger::commit_transition_atomically` before any external cloud RPC is dispatched.
  If `evaluate_admission` rejects the request or `commit_transition_atomically` fails, no `ProvisionInstance` effect is returned and no RPC may occur.
- **`audit_scoped_resources`:** Classifies observed `ScopedCloudResource` entries from `CloudSubstrate` using `nomos_core::offload::scope::classify_resource` (checking `HARD_DENY_LIST`, `managed_by = "nomos-offload"` with `offload-<job>`, and `managed-by = "offload-port"` legacy markers) into `DenyListed`, `ScopedManaged`, `LegacyAuditOnly`, and `UnlabeledAuditWarn` buckets.

### 2. Add `crates/bin/nomos-ctl`

`crates/bin/nomos-ctl` is the operator composition root wiring `nomos-app`, `nomos-core`, `nomos-store`, `nomos-store-sqlite`, `nomos-cloud`, `nomos-cloud-gcp`, `nomos-substrate`, `nomos-substrate-linux`, and `serde_json` using a zero-dependency `std::env::args()` parser:

- `nomos-ctl profiles --json`: Emits the compiled `nomos_core::offload::profiles::PROFILES` table as JSON so operator skills consume a single source of truth.
- `nomos-ctl budget --db <path>`: Opens `SqliteStore`, reads `BudgetSnapshot` for the requested or current billing month/day, and emits JSON headroom and cap status.
- `nomos-ctl burst plan --profile <name> --mins <u32> --job-id <id> --db <path>`: Samples `CLOCK_BOOTTIME` and `/proc/sys/kernel/random/boot_id` via `nomos_substrate_linux::boot_clock::current_clock_stamp`, runs `nomos_app::offload::plan_and_admit_launch`, commits the `OffloadTransition` atomically, and emits the JSON admission decision.
- `nomos-ctl audit --db <path>`: Reads active leases via `LeaseStore::list_active` and `BudgetSnapshot` suspect counts from `SqliteStore` and emits a JSON audit report.
- `nomos-ctl mesh status`: Reports the `fd4e:6f6d:6f73::/48` ULA prefix (`MESH_ULA_CIDR`) and control-plane summary from `nomos_core::mesh`.

## Consequences

- `nomos-app::offload` enforces the commit-before-RPC invariant without depending on SQLite, Linux syscalls, or GCP HTTP clients.
- `nomos-ctl` provides deterministic JSON output for operator scripts and skills without adding CLI-parsing dependencies to `Cargo.lock`.
- `nomos-store-sqlite` is now wired into a workspace binary, resolving the unused workspace dependency warning.
