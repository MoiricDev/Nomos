# ADR 0037: Mixed-Precision MoE Residency Knapsack, Cold-Skip Policy Variants, and I/O-Budgeted Look-Ahead Admission

- **Status:** Accepted
- **Date:** 2026-12-14

## Context

[ADR 0036](0036-moe-pin-manifest-lookahead-and-cold-skip.md) added greedy frequency-ordered variable-size pin-manifest planning, router look-ahead prefetch scheduling, and single-expert basis-point cold skipping to `nomos-core::dataplane::moe`. That baseline leaves three policy gaps when operating mixed-precision Mixture-of-Experts (MoE) checkpoints under tight VRAM and NVMe bandwidth envelopes:

1. **Multi-tier mixed-precision placement.** A greedy single-precision frequency list cannot trade off compact low-bit VRAM residency against higher-precision VRAM residency when experts differ in both quantized parcel size and routing-weighted sensitivity.
2. **Post-skip routing mass recovery.** Skipping low-weight cold experts without a policy choice either leaves the surviving router weights unnormalized or discards routing capacity that a resident substitute could cover.
3. **I/O bandwidth and predictor-recall admission.** Issuing look-ahead prefetches without bounding required NVMe read bandwidth against sustainable device throughput and predictor recall saturates the storage queue and degrades decode latency.

## Decision

Extend `nomos-core::dataplane::moe` (`#![no_std]`, `#![forbid(unsafe_code)]`, panic-free, zero floating-point arithmetic) with three deterministic policy primitives, reusing existing `ExpertId`, `ExpertTier`, `GATE_WEIGHT_BPS_SCALE`, and `MoePlanError` types:

1. **Deterministic Three-Tier Mixed-Precision Residency Knapsack (`plan_mixed_precision_knapsack`).** Represent per-expert routing weights in unsigned `u16` `Q0.16` fixed point (`0..=65_535`) and per-tier sensitivity gains in integer micro-nats (`u64`, $10^{-6}$ nats). Each expert chooses exactly one of three tiers in `ResidencyPrecisionTier`: `Cold` (zero VRAM units, zero gain), `VramCompact`, or `VramFull`. Solve the exact multiple-choice knapsack dynamic program over quantized `4096`-byte-aligned capacity units (`KnapsackBudget`) using `u128` weighted scores (`routing_weight_q16 * gain_micro_nats`). Sort candidates canonically by ascending `(layer, expert)` before planning, reject duplicate experts, zero or inverted tier sizes, or unaligned unit sizes, and break equal-score ties deterministically by favoring smaller `(layer, expert)` first, lower `ResidencyPrecisionTier` (`Cold` < `VramCompact` < `VramFull`), and minimum total VRAM units.
2. **Cold-Skip Policy Variants (`apply_cold_skip_policy`).** Extend `evaluate_cold_expert_skip` with `ColdSkipPolicy` (`Drop`, `Renormalize`, `RankSubstitute`) over a token's routed expert slice. VRAM-resident experts always execute under every variant. `Drop` omits skipped cold experts without altering surviving weights. `Renormalize` redistributes the surviving basis-point weights to sum to `10_000` bps (`GATE_WEIGHT_BPS_SCALE`) via exact integer largest-remainder apportionment with ascending `(layer, expert)` tie-breaking. `RankSubstitute` replaces each skipped cold expert with the highest-ranked unused `ExpertId` from a caller-supplied resident substitute list while preserving the skipped expert's basis-point weight.
3. **I/O-Budgeted Look-Ahead Admission (`admit_lookahead_prefetch`).** Admit look-ahead prefetching only when both the fixed-point NVMe bandwidth ceiling (`expected_misses_per_token * parcel_bytes_4k * tok_per_sec * 10_000 <= nvme_bw_bytes_per_sec * max_io_utilization_bps`, defaulting to `DEFAULT_IO_UTILIZATION_CAP_BPS = 7_000` for `0.70`) and the predictor recall gate (`observed_recall_bps >= min_recall_bps`) hold in exact `u128` arithmetic. Evaluate the bandwidth ceiling before the recall gate and return distinct `LookaheadAdmissionDecision` variants (`Admit`, `DenyIoBudgetExceeded`, `DenyRecallBelowGate`).

Hardware execution of mixed-precision GPU kernels, asynchronous DMA engines, and live model serving remains outside public `Nomos` in private estate development workspaces ([ADR 0028](0028-estate-zone-and-hybrid-vault.md)).

## Consequences

- `nomos-core::dataplane` remains the single owner of pure MoE residency, cold-skip, and look-ahead admission policies, anchored by `SM-DATAPLANE-007` (preserving `Q0.16` routing-weight scaling in `plan_mixed_precision_knapsack`), `SM-DATAPLANE-008` (preserving exact `10_000`-bps weight renormalization under `ColdSkipPolicy::Renormalize`), and `SM-DATAPLANE-009` (enforcing the `max_io_utilization_bps` bandwidth ceiling in `admit_lookahead_prefetch`).
- Complexity bounds are $O(N \cdot C + N \log N)$ time and $O(N \cdot C)$ auxiliary space for `plan_mixed_precision_knapsack` over $N$ experts and $C$ quantized capacity units, $O((K + S) \log(K + S))$ time and $O(K + S)$ auxiliary space for `apply_cold_skip_policy` over $K$ routed experts and $S$ resident substitutes, and $O(1)$ time and $O(1)$ auxiliary space for `admit_lookahead_prefetch`.
- No new crates, ports, floating-point types, or external dependencies are introduced.
