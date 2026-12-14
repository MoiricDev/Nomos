# ADR 0036: Variable-Size MoE Pin Manifests, Look-Ahead Prefetching, and Cold-Expert Skipping

- **Status:** Accepted
- **Date:** 2026-12-14

## Context

[ADR 0035](0035-moe-expert-tiering-and-crossover.md) introduced uniform-size three-tier Mixture-of-Experts (MoE) budget planning, exact integer roofline crossover selection, and a deterministic clock-eviction slab cache in `nomos-core::dataplane::moe`. The Wave 4 real-model routing study (`docs/research/2026-12-14-moe-real-routing-and-lookahead/`) established three structural facts that uniform slot division does not express:

1. **Non-uniform per-layer expert parcel sizes.** Mixed quantization layouts assign different `4096`-byte aligned byte lengths across layers (for example `6,193,152` bytes versus `7,139,328` bytes), and global per-expert frequency ranking outperforms contiguous whole-layer placement at equal VRAM byte budgets.
2. **Router look-ahead predictability.** Applying a future layer's router to the current residual stream predicts upcoming cold experts one to three layers ahead (`d >= 1`) with candidate width `w`, enabling asynchronous prefetch only for cold experts not already pinned in VRAM or resident in pinned host-RAM slots.
3. **Low-weight cold-expert skipping.** Dropping cold-tier experts whose normalized router gate weight falls below a fixed threshold removes a substantial fraction of cold executions with minimal generation log-likelihood drift, whereas VRAM-resident experts always execute.

## Decision

Extend `nomos-core::dataplane::moe` (`#![no_std]`, `#![forbid(unsafe_code)]`, panic-free) with three deterministic policy primitives:

1. **Variable-Size Byte-Budget Pin-Manifest Planner (`plan_variable_pin_manifest`).** Accept a `PinManifestBudget` (`usable_vram_bytes`, `shared_backbone_and_kv_bytes`, `safety_headroom_bytes`, `min_headroom_bytes`) and a slice of `ExpertPinCandidate` entries (`layer`, `expert`, `byte_len_4k`, `frequency`). Reject inverted headroom bounds, backbone overflow below `min_headroom_bytes`, zero or unaligned parcels, and duplicate `(layer, expert)` entries. When available VRAM after the shared backbone falls below `safety_headroom_bytes` while still meeting `min_headroom_bytes`, automatically shrink effective headroom to `min_headroom_bytes` and record `headroom_shrunk = true`. Rank candidates by descending `frequency` with ascending `(layer, expert)` tie-breaking, and greedily pack experts within the remaining VRAM byte budget without exceeding it.
2. **Look-Ahead Prefetch Scheduler (`plan_lookahead_prefetch`).** Accept a `LookaheadConfig` (`distance >= 1`, `candidate_width >= 1`, `total_moe_layers >= 1`), `current_layer`, ranked `predicted_experts` for `target_layer = current_layer + distance`, `vram_pinned`, and `resident_slots`. Return an empty plan with `target_layer = None` when `current_layer + distance >= total_moe_layers`. Otherwise preserve router rank order across at most `candidate_width` candidates while deduplicating against `vram_pinned`, `resident_slots`, and duplicate predictions.
3. **Fixed-Point Cold-Expert Gate-Weight Skip Policy (`evaluate_cold_expert_skip`).** Represent normalized router gate weights and the threshold `tau_bps` in integer basis points (`0..=10_000`, where `10_000` represents `1.0000`) so `#![no_std]` policy evaluation remains deterministic and exact. Reject values above `10_000`. Always return `ColdSkipDecision::Execute` for `ExpertTier::VramResident`, and return `ColdSkipDecision::SkipCold` for `HostPinnedArena` or `NvmePaged` experts if and only if `normalized_gate_weight_bps < tau_bps`.

Hardware execution of GPU kernels, asynchronous DMA prefetch streams, and live model serving remains outside public `Nomos` in private estate development workspaces ([ADR 0028](0028-estate-zone-and-hybrid-vault.md)).

## Consequences

- `nomos-core::dataplane` remains the single owner of pure MoE placement, prefetch scheduling, and cold-skip policy invariants, anchored by `SM-DATAPLANE-005` (preventing VRAM byte-budget overrun during variable-size packing) and `SM-DATAPLANE-006` (preventing cold-skip policy from dropping VRAM-resident experts).
- Complexity bounds are $O(N \log N)$ time and $O(N)$ auxiliary space for `plan_variable_pin_manifest` over $N$ candidates, $O((P + R + W) \log(P + R + W))$ time and $O(P + R + W)$ auxiliary space for `plan_lookahead_prefetch`, and $O(1)$ time and $O(1)$ auxiliary space for `evaluate_cold_expert_skip`.
- No new crates, ports, or external dependencies are introduced.
