# Slice 28: Mixed-Precision MoE Residency Knapsack, Cold-Skip Policy Variants, and I/O-Budgeted Look-Ahead Admission

## Scope

Extend `nomos-core::dataplane::moe` with three pure `#![no_std]` integer-only Mixture-of-Experts (MoE) policy primitives specified in [ADR 0037](../../adr/0037-moe-mixed-precision-knapsack-and-io-budget.md): exact mixed-precision residency knapsack planning over up to three resident precision tiers (`VramLow`, `VramMid`, `VramHigh`) plus optional `Cold` offload (`allow_cold`) with bounded `MAX_KNAPSACK_CELLS` allocation, cold-skip policy variants (`Drop`, `Renormalize`, `RankSubstitute` with same-layer non-routed-cold enforcement), and fixed-point milli-miss I/O-budgeted look-ahead prefetch admission with recall gating.

## Layers

| Layer | Status | Paths |
| --- | --- | --- |
| `crates/core/` | **Touched** | `crates/core/nomos-core/src/dataplane/moe.rs`, `crates/core/nomos-core/src/dataplane/mod.rs` |
| `crates/ports/` | Untouched | — |
| `crates/app/` | Untouched | — |
| `crates/adapters/` | Untouched | — |
| `crates/bin/` | Untouched | — |
| `nix/` | Untouched | — |
| `docs/` & `tests/` | **Touched** | `docs/adr/0037-*`, `docs/plans/slices/28-*`, `docs/architecture/capabilities.toml`, `docs/formal/oracle-map.md`, `crates/core/nomos-core/tests/dataplane_oracle.rs`, `tests/semantic-mutants/` |

## Capabilities

- **Extended:** `inference-dataplane` (`nomos-core::dataplane`), anchored by `SM-DATAPLANE-001` through `SM-DATAPLANE-009`.

## Complexity Evidence

| Function | Time Bound | Auxiliary Space | Named Variables |
| --- | --- | --- | --- |
| `plan_mixed_precision_knapsack` | $O(N \cdot C + N \log N)$ | $O(N \cdot C)$ | $N$ = expert candidate count, $C$ = quantized VRAM capacity units ($N \cdot (C + 1) \le \text{MAX\_KNAPSACK\_CELLS}$) |
| `apply_cold_skip_policy` | $O((K + S) \log(K + S) + K \cdot S)$ | $O(K)$ | $K$ = routed expert count, $S$ = resident substitute count |
| `admit_lookahead_prefetch` | $O(1)$ | $O(1)$ | — |

## Verification Oracles

- `SM-DATAPLANE-007`: preserving `Q0.16` routing-weight scaling in `plan_mixed_precision_knapsack`.
- `SM-DATAPLANE-008`: preserving exact `10_000`-bps gate-weight renormalization under `ColdSkipPolicy::Renormalize`.
- `SM-DATAPLANE-009`: enforcing the `max_io_utilization_bps` NVMe bandwidth ceiling in `admit_lookahead_prefetch`.
- Black-box integration tests and an independent brute-force knapsack enumerator oracle in `crates/core/nomos-core/tests/dataplane_oracle.rs`.
