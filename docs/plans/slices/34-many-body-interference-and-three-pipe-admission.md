# Slice 34: Many-Body Silicon Interference Guard and Three-Pipe Expert Admission

## Goal

Deliver two pure `#![no_std]` zero-allocation edge admission guards in `nomos-core` ([ADR 0042](../../adr/0042-many-body-silicon-interference-and-three-pipe-admission.md)). `ManyBodyInterferenceGuard` prevents single-channel Dynamic Random Access Memory (DRAM) collapse when Lookahead Asynchronous Routing (LAR) and Resident Cache Locking (RCL) execute together by enforcing microarchitecture-valid Load-Stream Fencing (LSF) (`AmdZen3 + Vmovntdqa` or `IntelCore + PrefetchNta`) and Coalesced Orthogonal WY Speculation (COWS) (`Fp32BushyTreeWy` with depth `1..=4`), while mapping missing telemetry to `Assessment::Indeterminate`. `ThreePipeExpertPlacement` (`admit_three_pipe_experts`) enforces per-layer expert partition conservation across Tier 0 Video Random Access Memory (VRAM), Tier 1 host RAM, and Tier 2 Non-Volatile Memory Express (NVMe) slabs. It also requires a `>= 256 MiB` Tier 0 VRAM free headroom reserve, Tier 1 host RAM headroom, and `4096`-byte `O_DIRECT` alignment on Tier 2 NVMe slabs. Wire both through `nomos-app::capabilities` and composable `nomos-ctl` Unix pipelines with seventeen-capability manifest parity.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core (`crates/core/`) | `nomos-core::governor::silicon`, `nomos-core::dataplane::moe` | Add `ManyBodyInterferenceGuard` and `ThreePipeExpertPlacement` (`admit_three_pipe_experts`) |
| Port (`crates/ports/`) | untouched | Keep all six port crates unconditionally `#![no_std]` |
| App (`crates/app/`) | `nomos-app::capabilities` | Export `evaluate_many_body_interference` and `evaluate_three_pipe_expert_admission` |
| Adapter (`crates/adapters/`) | untouched | No adapter changes |
| Bin (`crates/bin/`) | `nomos-ctl` | Add `silicon guard-interference`, `dataplane admit-three-pipe`, and update `nomos-ctl capabilities` to seventeen entries |

## Reuses

- `Assessment`, `Reason`, `Variance`, and `CollectionFailure` in `nomos-core`.
- `nomos-core::governor::silicon` silicon preflight and guard vocabulary.
- `nomos-core::dataplane::moe` `4096`-byte alignment conventions and `nomos-ctl::io` strict duplicate-key JSON stream helpers.

## Owns

- `many-body-interference-guard` (`nomos-core::governor::silicon::ManyBodyInterferenceGuard`), anchored by `SM-GOVERNOR-006`.
- `three-pipe-expert-admission` (`nomos-core::dataplane::moe::ThreePipeExpertPlacement`), anchored by `SM-DATAPLANE-016`.

## Oracle

- `many_body_silicon_interference_guard_oracle` (`SM-GOVERNOR-006`, N12) in `crates/core/nomos-core/tests/halda_and_silicon_governor_oracle.rs`.
- `three_pipe_expert_placement_admission_oracle` (`SM-DATAPLANE-016`, N12) in `crates/core/nomos-core/tests/dataplane_oracle.rs`.
- Black-box facade and composable CLI integration suites in `crates/app/nomos-app/tests/capability_facade_oracle.rs` and `crates/bin/nomos-ctl/tests/composable_capability_cli_oracle.rs`.
- Deterministic fuzz harnesses and seed corpora for `many-body-interference` and `three-pipe-admission` in `crates/bin/nomos-xtask/src/fuzz.rs` and `verification/fuzz/`.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `nomos_core::governor::silicon::ManyBodyInterferenceGuard::evaluate` | $O(1)$ | $O(1)$ | yes | proof and zero-alloc `#![no_std]` stack execution |
| `nomos_core::dataplane::moe::admit_three_pipe_experts` | $O(1)$ | $O(1)$ | yes | proof and zero-alloc `#![no_std]` stack execution |
| `nomos_core::dataplane::moe::ThreePipeExpertPlacement::admit` | $O(1)$ | $O(1)$ | yes | direct delegation proof |
| `nomos_app::capabilities::evaluate_many_body_interference` | $O(1)$ | $O(1)$ | no | direct delegation proof |
| `nomos_app::capabilities::evaluate_three_pipe_expert_admission` | $O(1)$ | $O(1)$ | no | direct delegation proof |

## ADRs and Trust-Boundary Commits

- [ADR 0042](../../adr/0042-many-body-silicon-interference-and-three-pipe-admission.md) (`Trust-Boundary: specification`).
- Frozen black-box oracle, semantic-mutant, and fuzz corpus commit (`Trust-Boundary: verifier`).
- Inside-out implementation commits for `core`, `app`, and `nomos-ctl` (`[implementation]`).
- Verification receipt commit (`Trust-Boundary: verifier`).

## Deletes

None.

## Depends On

- [ADR 0035](../../adr/0035-moe-expert-tiering-and-crossover.md), [ADR 0040](../../adr/0040-no-std-ports-and-composable-capability-cli.md), and [ADR 0041](../../adr/0041-post-von-neumann-silicon-governor-and-cold-slab-admission.md).

## Unchecked

- Live hardware performance-counter measurements of Advanced Micro Devices (AMD) Zen 3 `VMOVNTDQA` L3 victim bypass, live `FP32` bushy-tree `WY` kernel execution, and live `T0 || T1 || T2` `O_DIRECT` Direct Memory Access (DMA) timing on `g15-01` are outside pure core admission verification.
- Root-only Debian container semantic mutants run in CI rather than locally.
