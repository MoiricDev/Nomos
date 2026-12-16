# ADR 0041: Post-Von-Neumann Silicon Governor, Persistent Megakernel Guard, and Cold-Slab Admission

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

Running sparse Mixture-of-Experts (MoE) inference on `g15-01` exposes three hardware failure modes beyond three-tier placement and static hardware lockout checks ([ADR 0039](0039-halda-placement-silicon-governor-and-debloat.md), [ADR 0040](0040-no-std-ports-and-composable-capability-cli.md)). That host provides `4096 MiB` Video Random Access Memory (VRAM), `7270 MiB` usable post-Basic Input/Output System (BIOS) Random Access Memory (RAM), a Ryzen 7 5800H processor, and an SK hynix NVMe drive delivering `3359 MiB/s` over `O_DIRECT`.

First, Tier 2 NVMe storage now carries three distinct `4096`-byte aligned slabs: the base phrase table (`SGNTEGRM`), skill tables (`SkillEngram`), and cold expert weights (`SGNTMOE`), while Tier 1 host RAM pins only the hot Top-128 experts with operating-system headroom. Allowing model weights to spill into `zram` swap or admitting a `SGNTMOE` cold-expert `O_DIRECT` fetch whose latency meets or exceeds the Lookahead Expert Speculation (LES) and Multi-Token Prediction (MTP) compute overlap window causes silent tail-latency collapse.

Second, a persistent Streamed-Decode-Dispatch (SDD) megakernel on GeForce Ampere (`sm_86`, `20` Streaming Multiprocessors (SMs) with a hardware limit of `16` resident blocks per SM, or `320` concurrent blocks) deadlocks at the grid barrier if a launch requests more blocks than can reside concurrently (`requested_blocks > max_active_blocks_per_sm * sm_count`). Requesting GPU thread-block spin-polling over Peripheral Component Interconnect Express (PCIe) host memory instead of an asymmetric host-to-device doorbell also starves host-to-device (H2D) weight transfers.

Third, dynamic decode and prefill operation on `g15-01` requires coupling the monotonic `+45 MHz` clock-floor ratchet to `1350 MHz` steady decode and `1695 MHz` prefill burst targets while enforcing `amd-pstate-epp=performance` (`1600 MHz` Infinity Fabric Clock (`FCLK`)) across every execution phase and requiring real-time `SCHED_FIFO` priority admission for `io_uring` and doorbell pollers.

## Decision

1. **Pure `#![no_std]` Cold-Slab Admission (`nomos-core::dataplane::halda::ColdSlabAdmission`).** Extend `nomos-core::dataplane::halda` with `ColdSlabAdmission` and `admit_cold_slab`, delegating base three-tier checks to `plan_halda_three_tier` in $O(1)$ time and $O(1)$ auxiliary stack space with zero heap allocations. Admission requires Tier 0 VRAM within budget (`<= 4096 MiB` on `g15-01`), Tier 1 host RAM within usable budget after operating-system headroom, Tier 1 hot experts at or below `t1_max_hot_experts` (`128`), `t1_zram_isolated == true` with `zram_weight_spill_bytes == 0`, `4096`-byte `O_DIRECT` alignment across `SGNTEGRM`, `SkillEngram`, `SGNTMOE`, and prefetch reads, zero VRAM and zero RAM residency for `SGNTEGRM` and `SkillEngram`, Step-0 prefetch latency strictly below Layer 0-1 GPU compute, and `SGNTMOE` cold-expert `O_DIRECT` prefetch latency strictly below `les_mtp_overlap_window_us`.
2. **Pure `#![no_std]` Persistent Megakernel Occupancy Guard (`nomos-core::governor::silicon::MegakernelOccupancyGuard`).** Extend `nomos-core::governor::silicon` with `MegakernelOccupancyGuard::evaluate` executing in $O(1)$ time and $O(1)$ auxiliary stack space. Any launch with zero geometry fields or `u32` multiplication overflow returns `Assessment::Indeterminate` (preserving invariant N13). Any GeForce Ampere `sm_86` launch claiming `max_active_blocks_per_sm > 16`, any persistent grid with `requested_blocks > max_active_blocks_per_sm * sm_count` (`> 320` on `sm_86`), or any launch requesting `MegakernelDoorbellMode::PcieGpuSpinPoll` instead of `MegakernelDoorbellMode::AsymmetricDoorbellOnly` fails closed with `Assessment::Variance`.
3. **Pure `#![no_std]` Dynamic Decode, Prefill, and `SCHED_FIFO` Fabric Governor (`nomos-core::governor::silicon::EdgeSiliconGovernor`).** Compose `SiliconGovernor` inside `EdgeSiliconGovernor` (`step_edge_silicon_governor`), executing in $O(\lvert e \rvert)$ time over the `amd-pstate-epp` string length $\lvert e \rvert$ and $O(1)$ auxiliary stack space. The default `g15-01` profile targets `1350 MHz` steady decode and `1695 MHz` prefill burst with monotonic `+45 MHz` fault ratcheting capped at `1695 MHz`, requires `amd-pstate-epp=performance` and `fclk_mhz >= 1600 MHz` across every phase, and requires `PollerSchedulingPolicy::SchedFifo` inside configured priority bounds (`50..=90` by default within Linux `1..=99`). Missing SMU, EPP, or poller telemetry or invalid priority bounds return `Assessment::Indeterminate` (invariant N13).
4. **One-to-One Capability Registration, Application Facade, and Composable CLI.** Register `cold-slab-admission`, `megakernel-occupancy-guard`, and `edge-silicon-governor` as active capabilities in `docs/architecture/capabilities.toml` with non-empty `api_surface`, `cli_command`, `forbid_redefinition`, and active `SM-*` anchors (`SM-DATAPLANE-015`, `SM-GOVERNOR-004`, and `SM-GOVERNOR-005`). Expose typed `serde`-free wrappers in `nomos-app::capabilities` (`evaluate_cold_slab_admission`, `evaluate_megakernel_occupancy`, and `advance_edge_silicon_governor`) and Unix-pipeable subcommands in `nomos-ctl` (`halda admit-cold-slab`, `silicon guard-megakernel`, and `silicon govern-edge`) plus updated `nomos-ctl capabilities` parity with deterministic exit codes (`0` admitted, `2` usage or JSON parse failure, `3` domain rejection with structured JSON on `stdout` and `0` bytes on `stderr`).

```mermaid
flowchart LR
    Cold["SGNTEGRM, SkillEngram, SGNTMOE"] --> ColdGate["ColdSlabAdmission::evaluate"]
    ColdGate --> ColdRej(["Zram Spill, >128 Hot, or Prefetch >= Window"]) --> ExitThreeA["Reject (Exit 3)"]
    ColdGate --> ColdOk(["Aligned, Isolated, Slack > 0"]) --> Plan["ColdSlabPlan (Exit 0)"]
    Launch["SDD Grid and Doorbell Mode"] --> MegaGate["MegakernelOccupancyGuard::evaluate"]
    MegaGate --> MegaRej(["Blocks > SM*Cap or PCIe Spin-Poll"]) --> ExitThreeB["Assessment::Variance (Exit 3)"]
    MegaGate --> MegaOk(["Within Cap and AsymmetricDoorbellOnly"]) --> AdmitA["Assessment::Satisfied (Exit 0)"]
    Sample["Phase, SMU FCLK, EPP, Poller Policy"] --> EdgeGov["EdgeSiliconGovernor::step"]
    EdgeGov --> IndetLabel(["Missing Telemetry or Bad ABI"]) --> Indet["Assessment::Indeterminate (Exit 3)"]
    EdgeGov --> GovOk(["1350/1695 MHz, 1600 FCLK, EPP, SCHED_FIFO"]) --> AdmitB["Assessment::Satisfied (Exit 0)"]
```

## Consequences

- `nomos-core::dataplane::halda::ColdSlabAdmission` is the single owner of `cold-slab-admission`, reusing `plan_halda_three_tier` and anchored by `SM-DATAPLANE-015`.
- `nomos-core::governor::silicon::MegakernelOccupancyGuard` is the single owner of `megakernel-occupancy-guard`, reusing `GpuComputeClass` and `Assessment` and anchored by `SM-GOVERNOR-004`.
- `nomos-core::governor::silicon::EdgeSiliconGovernor` is the single owner of `edge-silicon-governor`, composing `SiliconGovernor` without duplicating ratchet or SMU state machines and anchored by `SM-GOVERNOR-005`.
- All six port crates under `crates/ports/*` remain untouched and unconditionally `#![no_std]`.
- `nomos-ctl capabilities --format json` reports all fifteen active capabilities in exact one-to-one parity with `docs/architecture/capabilities.toml`.
