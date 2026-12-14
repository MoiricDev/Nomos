# Slice 26: Three-Tier MoE Expert Placement, Crossover Policy, and Research

## Scope

Extend `nomos-core::dataplane` with pure `#![no_std]` Mixture-of-Experts (MoE) three-tier budget planning, CPU-versus-PCIe roofline crossover selection, and a zero-allocation fixed-slab NVMe pager state machine ([ADR 0035](../../adr/0035-moe-expert-tiering-and-crossover.md)), backed by Frozen-Proof oracles and neutral `E4`–`E6` empirical hardware receipts.

## Layers

| Layer | Status | Paths |
| --- | --- | --- |
| `crates/core/` | **Touched** | `crates/core/nomos-core/src/dataplane/moe.rs`, `crates/core/nomos-core/src/dataplane/mod.rs` |
| `crates/ports/` | Untouched | — |
| `crates/app/` | Untouched | — |
| `crates/adapters/` | Untouched | — |
| `crates/bin/` | Untouched | — |
| `nix/` | Untouched | — |
| `docs/` & `tests/` | **Touched** | `docs/adr/0035-*`, `docs/architecture/capabilities.toml`, `crates/core/nomos-core/tests/dataplane_oracle.rs`, `tests/semantic-mutants/`, `docs/research/` |

## Capabilities

- **Extended:** `inference-dataplane` (`nomos-core::dataplane`), anchored by `SM-DATAPLANE-001`, `SM-DATAPLANE-002`, `SM-DATAPLANE-003`, and `SM-DATAPLANE-004`.

## Complexity Evidence

| Function | Time Bound | Auxiliary Space | Named Variables |
| --- | --- | --- | --- |
| `plan_moe_tier_budget` | $O(1)$ | $O(1)$ | — |
| `select_expert_execution_mode` | $O(1)$ | $O(1)$ | — |
| `ExpertSlabCache::access` | $O(C)$ | $O(1)$ | $C$ = fixed slab slot count |

## Verification Oracles

- `SM-DATAPLANE-003`: rejecting backbone VRAM overflow in `plan_moe_tier_budget`.
- `SM-DATAPLANE-004`: preserving exact CPU-vs-PCIe batch crossover direction in `select_expert_execution_mode`.
- Black-box integration tests in `crates/core/nomos-core/tests/dataplane_oracle.rs`.
