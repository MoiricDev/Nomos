# Slice 27: Variable-Size MoE Pin Manifest, Look-Ahead Prefetch, and Cold-Skip Policy

## Scope

Extend `nomos-core::dataplane::moe` with three pure `#![no_std]` Mixture-of-Experts (MoE) policy primitives motivated by the Wave 4 real-model routing study (`E11`–`E14`) and specified in [ADR 0036](../../adr/0036-moe-pin-manifest-lookahead-and-cold-skip.md): variable-size byte-budget pin-manifest planning with automatic headroom shrinking, router look-ahead prefetch scheduling with residency deduplication, and basis-point fixed-point cold-expert gate-weight skipping.

## Layers

| Layer | Status | Paths |
| --- | --- | --- |
| `crates/core/` | **Touched** | `crates/core/nomos-core/src/dataplane/moe.rs`, `crates/core/nomos-core/src/dataplane/mod.rs` |
| `crates/ports/` | Untouched | — |
| `crates/app/` | Untouched | — |
| `crates/adapters/` | Untouched | — |
| `crates/bin/` | Untouched | — |
| `nix/` | Untouched | — |
| `docs/` & `tests/` | **Touched** | `docs/adr/0036-*`, `docs/plans/slices/27-*`, `docs/architecture/capabilities.toml`, `docs/formal/oracle-map.md`, `crates/core/nomos-core/tests/dataplane_oracle.rs`, `tests/semantic-mutants/` |

## Capabilities

- **Extended:** `inference-dataplane` (`nomos-core::dataplane`), anchored by `SM-DATAPLANE-001` through `SM-DATAPLANE-006`.

## Complexity Evidence

| Function | Time Bound | Auxiliary Space | Named Variables |
| --- | --- | --- | --- |
| `plan_variable_pin_manifest` | $O(N \log N)$ | $O(N)$ | $N$ = candidate expert count |
| `plan_lookahead_prefetch` | $O((P + R + W) \log(P + R + W))$ | $O(P + R + W)$ | $P$ = VRAM-pinned count, $R$ = resident-slot count, $W$ = bounded candidate width |
| `evaluate_cold_expert_skip` | $O(1)$ | $O(1)$ | — |

## Verification Oracles

- `SM-DATAPLANE-005`: preventing VRAM byte-budget overrun in `plan_variable_pin_manifest`.
- `SM-DATAPLANE-006`: preserving mandatory execution of `ExpertTier::VramResident` experts in `evaluate_cold_expert_skip`.
- Black-box integration tests in `crates/core/nomos-core/tests/dataplane_oracle.rs`.
