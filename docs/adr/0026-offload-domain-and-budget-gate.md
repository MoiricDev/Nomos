# ADR 0026: Pure Offload Domain, Micro-USD Budget Gate, and Hardware Matrix

- **Status.** Accepted
- **Date.** 2026-12-12

## Context

Heavy compilation, quantization, and test-suite workloads exceed local workstation thermal and memory envelopes and run on ephemeral Google Cloud Platform (GCP) Spot instances.
Before any port, adapter, or binary orchestrates cloud instances, `nomos-core` must own the pure domain semantics for budget admission, lifecycle transitions, resource scoping, and hardware compatibility under `#![no_std]` and `crates/core/PURITY.toml` ([ADR 0016](0016-core-purity.md)).
Floating-point billing arithmetic introduces rounding drift, unpersisted teardown retries risk leaked instances, and mismatched disk or network configurations fail late at the cloud API boundary.

## Decision

### 1. Add `crates/core/nomos-core/src/offload`

`nomos-core::offload` owns four pure `#![no_std]` + `alloc` modules with zero I/O, zero wall-clock calls, and zero panics:

- **`budget.rs` (K4 Micro-USD Budget Gate).** Represents all currency values as integer `u64` micro-USD (`$1.00 = 1_000_000`).
  Enforces `HARD_CAP = 40_000_000`, `SOFT_CAP = 36_000_000`, `DAILY_CAP = 1_330_000`, `DEFAULT_FIXED_OVERHEAD = 9_000_000`, `GCE_MIN_BILL_SECS = 60`, `TERMINATION_JITTER_SECS = 30`, and a rate volatility buffer (`115 / 100`).
  Computes reservation duration as `ceil_secs = (mins * 60 + 30).max(60)` and buffered rate as `(spot_uusd_per_sec * 115 + 99) / 100` using `u128` intermediate arithmetic to prevent overflow.
  Smooths early-month trajectory projection with `smooth_day = day.clamp(1, 31).max(3)` and fails closed whenever `suspect_unreaped_count > 0`.
- **`fsm.rs` (9-State Lifecycle and Lease Fencing).** Defines 9 states (`Init`, `Admitted`, `Provisioning`, `Running`, `DrainingCache`, `Teardown`, `SuspectUnreaped`, `VerifiedReaped`, `Archived`) and 15 events.
  A table-driven `transition(state, event, retries) -> Result<(State, u8), FsmError>` function persists the teardown retry counter inside `OffloadState`: `Teardown + ReapFailed` increments `retries` and enters `SuspectUnreaped` at `retries >= 3`, and `SuspectUnreaped + ReapConfirmed` transitions to `VerifiedReaped`.
  `step_offload(&OffloadState, OffloadInput) -> MachineDecision<OffloadState, OffloadEffect>` handles deterministic `ZoneStockout` traversal across `us-central1-{a,b,c,f}` and detects suspend or reboot lease staleness via `boot_id_hash != now.boot_id_hash || now.boottime_ns >= expires_boottime_ns || now.wall_epoch_secs >= expires_wall_secs`.
- **`scope.rs` (Deny-List and Dual Scope Check).** Protects baseline infrastructure names via a 5-entry built-in hard deny-list (`nomos-hub`, `nomos-telemetry-01`, `nomos-db`, `disk-nomos-telemetry-01-vol`, `disk-nomos-db-vol`) and exposes `classify_resource_with_deny_list` so operators can pass additional private protected resource names without hardcoding them in `nomos-core`.
  Authorizes mutation only when `managed_by == "nomos-offload"` and the resource name matches `offload-<job>` where `<job>` is 1 to 48 characters of `[a-z0-9-]` with no leading or trailing hyphen.
  Classifies legacy `offload-port` and `managed-by` labels as `LegacyAuditOnly` so they are never auto-mutated.
- **`profiles.rs` (Hardware-to-Disk Matrix).** Provides a compiled table of 7 Spot profiles (`c3d-highmem-8-lssd`, `c3-highmem-8`, `c3-highcpu-22`, `c3d-standard-30-lssd`, `c3d-highcpu-60`, `c4d-highcpu-32`, `c2d-highcpu-32`).
  `validate_worker_spec` enforces `IPV6_ONLY` networking, Debian or Ubuntu images, `HyperdiskBalanced` instead of `PdBalanced` on `C4*` and `N4*` machine families, and `-lssd` suffix presence whenever Local NVMe is requested (rejecting Local NVMe on `c3d-highcpu-60` and `c4d-*`).

### 2. Experiment E1 Verification Oracle

`crates/core/nomos-core/tests/offload_e1_oracle.rs` verifies the exhaustive $9 \times 15 = 135$ `(State, Event)` transition matrix and runs `proptest` fuzzing over launch requests, preemptions, zonal stockouts, lid-closed `boottime_ns` suspends, reboots, `+30s` jitter, and teardown failures.

## Consequences

- `nomos-core` retains strict `#![no_std]` purity with zero external dependencies and zero panics.
- Budget admission, lease fencing, scope classification, and hardware validation are testable at zero cloud spend (`$0` Experiment E1).
- Subsequent slices in `nomos-ports`, `nomos-app`, and `nomos-adapters` consume `nomos-core::offload` without duplicating policy or arithmetic.
