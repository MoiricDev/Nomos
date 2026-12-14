# ADR 0035: Three-Tier Mixture-of-Experts Placement and Split-Compute Crossover

- **Status:** Accepted
- **Date:** 2026-12-13

## Context

[ADR 0034](0034-inference-dataplane-and-storage-boundaries.md) established pure storage, alignment, and fabric-clock validators in `nomos-core::dataplane`, and the Wave 1 hardware grounding run (`docs/research/2026-12-13-zero-copy-inference-dataplane/`) measured a strict three-tier bandwidth hierarchy on edge Linux inference appliances: high-bandwidth VRAM, medium-bandwidth host DRAM, a narrower PCIe host-to-device bus with a minimum burst threshold for fabric promotion, and a `4096`-byte aligned `io_uring` `ReadFixed` NVMe stream.

Mixture-of-Experts (MoE) checkpoints exceed single-GPU VRAM capacity while activating only a sparse subset of expert slabs per token. Placing experts blindly across tiers causes two failures: saturating the PCIe bus with single-token weight copies when local host-memory compute is faster than PCIe transfer, or spilling cold experts through operating-system `mmap` and triggering compressed-swap thrashing.

## Decision

Extend `nomos-core::dataplane` (`#![no_std]`, `#![forbid(unsafe_code)]`, panic-free) with three pure policy primitives in `crates/core/nomos-core/src/dataplane/moe.rs`:

1. **Deterministic Three-Tier Expert Budget Planner (`plan_moe_tier_budget`).** Given usable VRAM, shared backbone plus KV-cache bytes, pinned host-RAM arena capacity, layer and expert counts, and `4096`-byte aligned expert parcel size, deterministically partition experts across `VramResident`, `HostPinnedArena`, and `NvmePaged` tiers while flagging parcels below the hardware transfer floor.
2. **Exact Integer Roofline Crossover (`select_expert_execution_mode`).** Compare single-batch host-RAM in-place execution against PCIe weight streaming plus batched GPU execution using overflow-safe `u128` cross-multiplication (`batch * pcie_bw * vram_bw < ram_bw * (vram_bw + pcie_bw)`), returning `CpuInPlaceAvx` below crossover and `GpuAsyncH2dDma` at or above crossover.
3. **Zero-Allocation Fixed-Slab Pager (`ExpertSlabCache`).** Track pinned host-RAM expert slots with a deterministic clock hand and emit `Hit` or `PageInFixed` decisions with `4096`-byte aligned file offsets and byte lengths.

Hardware execution of `io_uring` paging, AVX2 kernels, CUDA graphs, and live model serving remains outside public `Nomos` in private estate development workspaces, keeping public `Nomos` host-agnostic ([ADR 0028](0028-estate-zone-and-hybrid-vault.md)).

## Consequences

- `nomos-core::dataplane` owns all pure MoE placement, crossover, and slab-cache eviction invariants, anchored by semantic mutants `SM-DATAPLANE-003` and `SM-DATAPLANE-004`.
- All complexity bounds are $O(1)$ for budget and crossover calculation and $O(C)$ time with $O(0)$ per-access heap allocations for a fixed slab cache of capacity $C$.
- Empirical hardware validation (`E4`–`E6`) records neutral benchmark receipts under `docs/research/`.
