# ADR 0039: Halda-DP Edge Placement, Phase-Aware Silicon Governor, and Tooling Debloat

- **Status:** Accepted
- **Date:** 2026-12-15

## Context

Running disaggregated Mixture-of-Experts (MoE) inference across a heterogeneous local edge cluster (`g15-01` with a 4 GiB Video Random Access Memory (VRAM) Graphics Processing Unit (GPU) and `fedora-blade` with a bounded 6 GiB daily-driver cgroup pool over 2.5-Gigabit Ethernet (2.5GbE)) exposes two control-plane failures when left to ad-hoc heuristics. First, naive layer placement ignores Round-Trip Time (RTT) hops, node Random Access Memory (RAM) limits, and Linux Pressure Stall Information (PSI) headroom on a daily-driver peer, causing remote overcommitment or workstation stutter. Second, mobile Dynamic Voltage and Frequency Scaling (DVFS) and gaming boost curves run Streaming Multiprocessor (SM) clocks at peak voltage during memory-bandwidth-bound decode while starving Ryzen System Management Unit (SMU) power budgets during hybrid CPU and GPU execution, and aggressive underclocking on non-Error-Correcting Code (ECC) consumer silicon risks silent bit flips without an automatic clock-floor ratchet.

Separately, the development tooling crate `nomos-xtask` imports the `jsonschema` crate (approximately 90 transitive crates) solely to validate two fixed Draft 2020-12 schemas (`record.schema.json` and `verification/receipt.schema.json`), and `nomos-ctl` unconditionally links `tokio` and `nomos-cloud-gcp` even for synchronous offline SQLite budget and mesh commands.

## Decision

1. **Pure `#![no_std]` Halda-DP Edge Placement Planner (`nomos-core::dataplane::halda`).** Add `plan_halda_placement` to assign $L \le 128$ model layers across $M \le 16$ heterogeneous edge nodes in $O(L \cdot M)$ time and $O(M)$ auxiliary stack space with zero heap allocations and integer-only arithmetic. Each node declares `ram_budget_bytes`, `link_kind` (`LocalPcie`, `Lan25GbE`, or `TailscaleOverlay`), `rtt_us`, `bandwidth_mb_per_s`, `psi_some_bps`, `psi_yield_threshold_bps`, and `compute_us_per_mib`. Any node with `psi_some_bps >= psi_yield_threshold_bps` yields immediately and is excluded from placement; any non-local node with `rtt_us > max_stage_rtt_us` is excluded. Remaining eligible nodes are scored per layer by compute latency, proportional PSI penalty, and inter-node hop RTT plus activation serialization latency, rejecting any cluster whose eligible RAM cannot hold the requested layers without overcommit.
2. **Pure `#![no_std]` Phase-Aware Silicon Governor (`nomos-core::governor::silicon`).** Add `SiliconGovernor` and `step_silicon_governor` executing in $O(1)$ time and $O(1)$ space across three profiles (`Prefill`, `DecodeKnee`, and `HybridMoE`) coupled to Cezanne `ryzen_smu_drv` `pm_table` version `0x00400005` (`SmuClockFrame` from `nomos-core::dataplane::smu`) and GPU DVFS targets. Any `SiliconHealthSignal` fault (`AbftBitFlip`, `SmidCanaryFault`, `NonEccPageBitRot`, or `MercurialCoreStall`) monotonically ratchets `sm_clock_floor_mhz` upward by `CLOCK_FLOOR_RATCHET_STEP_MHZ` (`+45 MHz`, clamped to `max_sm_clock_mhz`), escalates `SiliconHealthStatus` to `Ratcheted` or `Quarantined`, and surfaces `Assessment::Variance(Variance::Broken)`. Missing SMU or GPU clock observations or an unrecognized SMU table version return `Assessment::Indeterminate` (preserving invariant N13) without lowering the floor.
3. **Pure-Rust Bounded Schema Validator in `nomos-xtask`.** Remove `jsonschema` from the workspace root `Cargo.toml`, `crates/bin/nomos-xtask/Cargo.toml`, and `Cargo.lock`, replacing it with `crates/bin/nomos-xtask/src/schema.rs`: a bounded-depth, backtracking-free validator executing in $O(B)$ time over input byte size $B$ supporting the exact Draft 2020-12 keyword set, ISO 8601 `date` format, and anchored pattern classes used by `record.schema.json` and `verification/receipt.schema.json`.
4. **Feature-Isolated `nomos-ctl` and NixOS 26.11 Governor Options.** Gate `nomos-cloud-gcp` and `tokio` in `crates/bin/nomos-ctl` behind an opt-in `cloud-gcs` feature so default offline SQLite and mesh commands compile without async HTTP transport while failing closed if `--gcs-bucket` is requested without `cloud-gcs`. Add `nix/modules/silicon-governor.nix` (and `services.nomos.mesh.inferenceSlice` / `edgeGpuCell.enableSiliconGovernor` wiring) grounded against pinned NixOS 26.11 options.

```mermaid
flowchart LR
    Nodes["Edge Nodes and PSI Telemetry"] --> Halda["plan_halda_placement"]
    Halda --> YieldLabel(["PSI >= Threshold or RTT > Cap"]) --> Yield["Exclude Node"]
    Halda --> FitLabel(["Eligible RAM Fits"]) --> Plan["HaldaPlacementPlan"]
    Smu["ryzen_smu_drv 0x00400005 and Health Signal"] --> Gov["step_silicon_governor"]
    Gov --> MissingLabel(["Missing Telemetry or Bad ABI"]) --> Indet["Assessment::Indeterminate"]
    Gov --> FaultLabel(["Hardware Health Fault"]) --> Ratchet["Ratchet +45 MHz Floor and Assessment::Variance"]
    Gov --> OkLabel(["Healthy Above Floor"]) --> Sat["Assessment::Satisfied"]
```

## Consequences

- `nomos-core::dataplane::halda` is the single owner of `halda-edge-placement`, anchored by `SM-DATAPLANE-012` (daily-driver PSI yield exclusion) and `SM-DATAPLANE-013` (per-node RAM budget and remote RTT ceiling enforcement).
- `nomos-core::governor::silicon` is the single owner of `silicon-governor`, reusing `SmuClockFrame` from `nomos-core::dataplane::smu` and `Assessment` from `nomos-core::assessment`, anchored by `SM-GOVERNOR-001` (preserving `Assessment::Indeterminate` on missing or mismatched SMU telemetry under N13) and `SM-GOVERNOR-002` (enforcing the monotonic `+45 MHz` clock-floor ratchet and `Assessment::Variance(Variance::Broken)` hardware-health escalation).
- Removing `jsonschema` eliminates its transitive crate closure from `Cargo.lock` while preserving identical acceptance and rejection behavior on every shipped research snapshot and verification receipt.
- Default `nomos-ctl` builds omit `tokio` and `nomos-cloud-gcp` for offline SQLite workflows while retaining `--features cloud-gcs` for live GCS prefix audits.
