# ADR 0042: Many-Body Silicon Interference Guard and Three-Pipe Expert Admission

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

Running sparse Mixture-of-Experts (MoE) inference across three concurrent memory pipes on `g15-01` introduces two physical failure modes not covered by prior cold-slab or occupancy guards ([ADR 0035](0035-moe-expert-tiering-and-crossover.md), [ADR 0041](0041-post-von-neumann-silicon-governor-and-cold-slab-admission.md)). That host couples a single-channel Dynamic Random Access Memory (DRAM) controller (`dram_channels == 1`) with an Advanced Micro Devices (AMD) Zen 3 processor. It provides `4096 MiB` of Video Random Access Memory (VRAM), `7270 MiB` of usable host RAM, and `O_DIRECT` Non-Volatile Memory Express (NVMe) storage.

First, activating Lookahead Asynchronous Routing (LAR) alongside Resident Cache Locking (RCL) on a single DRAM channel saturates the last-level cache and memory controller unless two compensating mechanisms run together. Load-Stream Fencing (LSF) prevents cold expert weight reads from evicting live state from the L3 victim cache by issuing microarchitecture-appropriate non-temporal loads: `VMOVNTDQA` on AMD Zen 3 or `PREFETCHNTA` on Intel Core. Issuing `PREFETCHNTA` on AMD Zen 3 does not bypass L3 victim promotion on write-back pages and degrades memory bandwidth, so that pairing is a configuration variance. Coalesced Orthogonal WY Speculation (COWS) bounds speculative tree-accumulation memory traffic by requiring the `FP32` bushy-tree `WY` kernel (`Fp32BushyTreeWy`) at a maximum tree depth of `4` (`1..=4`). Launching `LAR + RCL` on single-channel DRAM without both valid `LSF` and valid `COWS` triggers many-body memory-controller collapse.

Second, executing Tier 0 Graphics Processing Unit (GPU) VRAM experts, Tier 1 host RAM experts, and Tier 2 NVMe cold experts simultaneously (`T0 || T1 || T2`) requires strict partition conservation and memory headroom invariants. Every expert in a layer must belong to exactly one pipe (`t0_vram_experts + t1_ram_experts + t2_nvme_experts == total_experts_per_layer`). Tier 0 VRAM must retain at least `256 MiB` of free headroom after accounting for shared trunk weights, Multi-Token Prediction (MTP) head weights, recurrent state, attention key-value cache, and Tier 0 experts so device runtime workspace allocations do not fault. Tier 1 host RAM must stay within usable host memory after operating-system headroom, and Tier 2 NVMe expert slabs and slab offsets must align to `4096`-byte `O_DIRECT` pages.

## Decision

1. **Pure `#![no_std]` Many-Body Silicon Interference Guard (`nomos-core::governor::silicon::ManyBodyInterferenceGuard`).** Add `ManyBodyInterferenceGuard::evaluate` in `nomos-core::governor::silicon` executing in $O(1)$ time and $O(1)$ auxiliary stack space with zero heap allocations. Missing required telemetry (`dram_channels: None`, `cpu_microarch: None`, `lsf_stream_op: None` while `lsf_enabled`, or `cows_kernel`/`cows_max_tree_depth: None` while `cows_enabled`) or `dram_channels == 0` returns `Assessment::Indeterminate` (`admitted = false`), preserving invariant N13. Enabling `LSF` with an incompatible microarchitecture stream instruction (including `AmdZen3 + PrefetchNta`, `IntelCore + Vmovntdqa`, or `TemporalDefault`) returns `Assessment::Variance(Variance::ValueDiffers)`. Enabling `COWS` with a non-`Fp32BushyTreeWy` kernel or `cows_max_tree_depth` outside `1..=4` returns `Assessment::Variance(Variance::ValueDiffers)`. On single-channel DRAM (`dram_channels == 1`), activating `LAR + RCL` without both valid `LSF` and valid `COWS` returns `Assessment::Variance(Variance::Broken)` (`admitted = false`). Activating all four pillars (`LSF + RCL + COWS + LAR`) with valid hardware pairings returns `Assessment::Satisfied` (`admitted = true`).
2. **Pure `#![no_std]` Three-Pipe Expert Admission (`nomos-core::dataplane::moe::ThreePipeExpertPlacement` and `admit_three_pipe_experts`).** Extend `nomos-core::dataplane::moe` with `ThreePipeBudget`, `ThreePipeExpertPlacement`, `ThreePipeAdmissionPlan`, `ThreePipeAdmissionError`, and `admit_three_pipe_experts` executing in $O(1)$ time and $O(1)$ auxiliary stack space with zero heap allocations. Admission enforces `t0_vram_experts + t1_ram_experts + t2_nvme_experts == total_experts_per_layer`, `t0_min_vram_headroom_bytes >= 256 MiB` with `t0_vram_free_bytes >= t0_min_vram_headroom_bytes` after trunk, MTP, state, key-value cache, and Tier 0 experts, Tier 1 host RAM within `t1_ram_budget_bytes - t1_os_headroom_bytes`, `4096`-byte `O_DIRECT` alignment on Tier 2 NVMe slab size and offset, and Tier 2 NVMe total bytes within `t2_nvme_budget_bytes`. All multiplications and additions use checked `u64` arithmetic.
3. **One-to-One Capability Registration, Application Facade, and Composable CLI.** Register `many-body-interference-guard` (`SM-GOVERNOR-006`) and `three-pipe-expert-admission` (`SM-DATAPLANE-016`) as active capabilities in `docs/architecture/capabilities.toml` with single-owner symbols, `api_surface`, `cli_command`, and `forbid_redefinition` patterns. Export `evaluate_many_body_interference` and `evaluate_three_pipe_expert_admission` in `nomos-app::capabilities`. Expose `nomos-ctl silicon guard-interference` and `nomos-ctl dataplane admit-three-pipe` with strict fail-closed JSON object/key/type validation, duplicate JSON key rejection, duplicate CLI flag rejection, and deterministic exit codes (`0` admitted, `2` usage or JSON parse failure, `3` domain rejection with JSON on `stdout` and `0` bytes on `stderr`), updating `nomos-ctl capabilities` to seventeen entries in parity with `docs/architecture/capabilities.toml`.

```mermaid
flowchart LR
    Obs["DRAM Channels, CPU, LSF, RCL, COWS, LAR"] --> Guard["ManyBodyInterferenceGuard::evaluate"]
    Guard --> IndetLbl(["Missing Telemetry or Zero Channels"]) --> Indet["Assessment::Indeterminate (Exit 3)"]
    Guard --> ValLbl(["Zen3+PrefetchNta or COWS Depth > 4"]) --> ValDiff["Variance::ValueDiffers (Exit 3)"]
    Guard --> BrkLbl(["1-Ch LAR+RCL Without LSF and COWS"]) --> Broken["Variance::Broken (Exit 3)"]
    Guard --> OkLbl(["Valid LSF+RCL+COWS+LAR"]) --> Sat["Assessment::Satisfied (Exit 0)"]
    Pipe["T0 VRAM, T1 RAM, T2 NVMe Experts"] --> Admit["admit_three_pipe_experts"]
    Admit --> RejLbl(["Partition Mismatch, <256 MiB T0, T1 RAM Exceeded, or Unaligned T2"]) --> Rej["ThreePipeAdmissionError (Exit 3)"]
    Admit --> PlanLbl(["Conserved, >=256 MiB T0, 4 KiB Aligned"]) --> Plan["ThreePipeAdmissionPlan (Exit 0)"]
```

## Consequences

- `nomos-core::governor::silicon::ManyBodyInterferenceGuard` is the single owner of `many-body-interference-guard`, reusing `Assessment`, `Reason`, `Variance`, and `CollectionFailure`, and anchored by `SM-GOVERNOR-006`.
- `nomos-core::dataplane::moe::ThreePipeExpertPlacement` and `admit_three_pipe_experts` are the single owner of `three-pipe-expert-admission`, anchored by `SM-DATAPLANE-016`.
- All six port crates under `crates/ports/*` and all adapters under `crates/adapters/*` remain untouched.
- `nomos-ctl capabilities --format json` reports all seventeen active capabilities in exact parity with `docs/architecture/capabilities.toml`.
