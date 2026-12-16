# Slice 33: Post-Von-Neumann Silicon Governor, Persistent Megakernel Guard, and Cold-Slab Admission

## Goal

Deliver three pure `#![no_std]` edge admission invariants in `nomos-core` ([ADR 0041](../../adr/0041-post-von-neumann-silicon-governor-and-cold-slab-admission.md)). `ColdSlabAdmission` validates `SGNTEGRM`, `SkillEngram`, and `SGNTMOE` Tier 2 NVMe admission with Top-128 Tier 1 RAM, `zram` isolation, and `LES`/`MTP` prefetch overlap slack. `MegakernelOccupancyGuard` enforces `sm_86` persistent block deadlock limits and `AsymmetricDoorbellOnly` synchronization. `EdgeSiliconGovernor` couples `1350 MHz` steady decode, `1695 MHz` prefill burst ratcheting, `amd-pstate-epp=performance` at `1600 MHz` `FCLK`, and `SCHED_FIFO` poller priority admission. Wire all three through `nomos-app::capabilities` and composable `nomos-ctl` Unix pipelines with fifteen-capability manifest parity.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core (`crates/core/`) | `nomos-core::dataplane::halda`, `nomos-core::governor::silicon` | Add `ColdSlabAdmission`, `MegakernelOccupancyGuard`, and `EdgeSiliconGovernor` |
| Port (`crates/ports/`) | untouched | Keep all six port crates unconditionally `#![no_std]` |
| App (`crates/app/`) | `nomos-app::capabilities` | Export `evaluate_cold_slab_admission`, `evaluate_megakernel_occupancy`, and `advance_edge_silicon_governor` |
| Adapter (`crates/adapters/`) | untouched | No adapter changes |
| Bin (`crates/bin/`) | `nomos-ctl` | Add `halda admit-cold-slab`, `silicon guard-megakernel`, `silicon govern-edge`, and update `nomos-ctl capabilities` to fifteen entries |

## Reuses

- `plan_halda_three_tier`, `HALDA_ENGRAM_PAGE_BYTES`, `G15_VRAM_BUDGET_BYTES`, `G15_USABLE_RAM_BYTES`, and `G15_NVME_ODIRECT_MIB_PER_S` in `nomos-core::dataplane::halda`.
- `SiliconGovernor`, `GpuComputeClass`, `AMD_PSTATE_EPP_PERFORMANCE`, `CLOCK_FLOOR_RATCHET_STEP_MHZ`, and `RYZEN_SMU_PM_TABLE_VERSION_CEZANNE` in `nomos-core::governor::silicon`.
- `Assessment`, `Reason`, `Variance`, and `CollectionFailure` in `nomos-core`.

## Owns

- `cold-slab-admission` (`nomos-core::dataplane::halda::ColdSlabAdmission`), anchored by `SM-DATAPLANE-015`.
- `megakernel-occupancy-guard` (`nomos-core::governor::silicon::MegakernelOccupancyGuard`), anchored by `SM-GOVERNOR-004`.
- `edge-silicon-governor` (`nomos-core::governor::silicon::EdgeSiliconGovernor`), anchored by `SM-GOVERNOR-005`.

## Oracle

- `cold_slab_sgntmoe_skill_engram_admission_oracle` (`SM-DATAPLANE-015`, N12) in `crates/core/nomos-core/tests/halda_and_silicon_governor_oracle.rs`.
- `megakernel_occupancy_deadlock_and_doorbell_guard_oracle` (`SM-GOVERNOR-004`, N12) in `crates/core/nomos-core/tests/halda_and_silicon_governor_oracle.rs`.
- `edge_silicon_governor_fabric_clock_and_sched_fifo_oracle` (`SM-GOVERNOR-005`, N12) in `crates/core/nomos-core/tests/halda_and_silicon_governor_oracle.rs`.
- Black-box facade and composable CLI integration suites in `crates/app/nomos-app/tests/capability_facade_oracle.rs` and `crates/bin/nomos-ctl/tests/composable_capability_cli_oracle.rs`.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `nomos_core::dataplane::halda::ColdSlabAdmission::evaluate` | $O(1)$ | $O(1)$ | yes | proof and zero-alloc `#![no_std]` stack execution |
| `nomos_core::governor::silicon::MegakernelOccupancyGuard::evaluate` | $O(1)$ | $O(1)$ | yes | proof and zero-alloc `#![no_std]` stack execution |
| `nomos_core::governor::silicon::EdgeSiliconGovernor::step` | $O(\lvert e \rvert)$ | $O(1)$ | yes | proof over `amd-pstate-epp` length $\lvert e \rvert$ |
| `nomos_app::capabilities::evaluate_cold_slab_admission` | $O(1)$ | $O(1)$ | no | direct delegation proof |
| `nomos_app::capabilities::evaluate_megakernel_occupancy` | $O(1)$ | $O(1)$ | no | direct delegation proof |
| `nomos_app::capabilities::advance_edge_silicon_governor` | $O(\lvert e \rvert)$ | $O(1)$ | no | direct delegation proof |

## ADRs and Trust-Boundary Commits

- [ADR 0041](../../adr/0041-post-von-neumann-silicon-governor-and-cold-slab-admission.md) (`Trust-Boundary: specification`).
- Frozen black-box oracle and semantic-mutant commit (`Trust-Boundary: verifier`).
- Inside-out implementation commits for `core`, `app`, and `nomos-ctl` (`[implementation]`).
- Verification receipt commit (`Trust-Boundary: verifier`).

## Deletes

None.

## Depends On

- [ADR 0039](../../adr/0039-halda-placement-silicon-governor-and-debloat.md) and [ADR 0040](../../adr/0040-no-std-ports-and-composable-capability-cli.md).

## Unchecked

- Live kernel `SCHED_FIFO` `sched_setscheduler` syscalls, live NVMe `io_uring` `O_DIRECT` DMA timing, and live `sm_86` persistent kernel launches on `g15-01` hardware are outside pure core admission verification.
- Root-only Debian container semantic mutants run in CI rather than locally.
