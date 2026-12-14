# Three-Tier Mixture-of-Experts Inference Dataplane Grounding (E4–E6)

## Scope

This snapshot records empirical hardware validation for [ADR 0035](../../adr/0035-moe-expert-tiering-and-crossover.md) and [Slice 26](../../plans/slices/26-moe-expert-tiering-and-research.md) on a single-GPU NixOS 26.11 edge inference appliance (`4 GiB` GDDR6 VRAM with `3,790 MiB` usable, `7.1 GiB` single-channel DDR4-3200 host RAM, 8-core Zen 3 CPU, `ext4` NVMe SSD, Linux `7.4.0-rc6`, OpenRM `620.85.02`, CUDA `13.5`).

All measurements ran after removing legacy background services so `0 MiB` VRAM and `6.32 GiB` host RAM were free at baseline.

## Summary of Findings

1. **`E4` — Split-Compute vs. PCIe Crossover (`LFM2.5-8B-A1B` `Q4_K_M` `4.80 GiB`):** `nomos_core::dataplane::select_expert_execution_mode` predicted the exact silicon crossover (`batch = 3`) across all six tested batch sizes (`1, 2, 3, 4, 8, 16`). At `batch = 1`, in-place Zen 3 AVX2 execution over pinned host RAM (`15.31 ms/tok` at `18.2 GB/s`, including `0.30 ms` for 22 layers of `8 KiB` activation handoffs) beat asynchronous PCIe Gen3 x8 expert streaming (`40.86 ms/tok` at `6.67 GB/s`) by `2.67×`. At `batch = 3`, PCIe streaming (`13.62 ms/tok`) overtook CPU execution (`14.24 ms/tok`), reaching `2.55 ms/tok` at `batch = 16` (`4.81×` faster than CPU).
2. **`E5` — Three-Tier `io_uring` `ReadFixed` NVMe Expert Paging vs. `mmap` (`LFM2.5-8B-A1B` `Q8_0` `8.39 GiB`):** On an oversubscribed `8.39 GiB` `4096`-byte aligned GGUF v3 checkpoint exceeding physical host RAM (`7.1 GiB`), `ExpertSlabCache` paired with `O_DIRECT` `io_uring` `ReadFixed` (`M3`) achieved `52.1 ms/tok` `p50` (`115.3 ms` `p99`, `58%` cache hit rate, `3.28 GiB/s` NVMe, `+1.4 MiB` page cache, `0` `zram` swap-outs) under Zipf router skew, compared to `mmap` (`M0`) at `356.2 ms/tok` `p50` (`1,334.9 ms` `p99`, `+3,180 MiB` page cache, `382` swap-outs)—a `6.84×` median and `11.58×` tail latency improvement.
3. **`E6` / `E6b` — End-to-End Hybrid MoE vs. Pure-VRAM Dense Showdown (`llama.cpp` `b13171` CUDA `13.5`):** Pure-VRAM `Qwen3.5-4B` (`2.55 GiB` `Q4_K_M`) decoded at `55.1 tok/s` (`317 tok/s` prefill, `3,100 MiB` VRAM, `10/10` tool-calling and no-tool abstention accuracy). Hybrid `LFM2.5-8B-A1B` (`4.80 GiB` `Q4_K_M`, `8.3B` total / `1.5B` active) decoded at `41.6 tok/s` (`99 tok/s` prefill, `2,812 MiB` VRAM, `1,157 MiB` host RAM, `10/10` tool-calling and abstention) with layers `12..23` on CPU, and reached `54.1 tok/s` (`141 tok/s` prefill, `3,598 MiB` VRAM—`98.2%` of pure-VRAM `4B` speed) when tightening VRAM pinning to layers `0..15` (`blk.16..23` on Zen 3 RAM).

## E4 Crossover Table (`44` Cold `6.19 MB` Experts = `272.5 MB` / Step)

| Batch | Predicted (`nomos-core`) | `M1` PCIe H2D (`ms/tok`) | `M1` PCIe (`GB/s`) | `M2` Zen 3 AVX2 (`ms/tok`) | `M2` RAM (`GB/s`) | `M2` 22-Layer Handoff (`ms`) | Measured Winner |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `1` | `CpuInPlaceAvx` | `40.86` | `6.67` | `15.31` | `18.2` | `0.30` | `CpuInPlaceAvx` (`2.67×`) |
| `2` | `CpuInPlaceAvx` | `20.43` | `6.67` | `14.38` | `19.2` | `0.33` | `CpuInPlaceAvx` (`1.42×`) |
| `3` | `GpuAsyncH2dDma` | `13.62` | `6.67` | `14.24` | `19.3` | `0.35` | `GpuAsyncH2dDma` (`1.05×`) |
| `4` | `GpuAsyncH2dDma` | `10.21` | `6.67` | `13.82` | `19.9` | `0.42` | `GpuAsyncH2dDma` (`1.35×`) |
| `8` | `GpuAsyncH2dDma` | `5.11` | `6.67` | `12.74` | `21.5` | `0.72` | `GpuAsyncH2dDma` (`2.49×`) |
| `16` | `GpuAsyncH2dDma` | `2.55` | `6.67` | `12.27` | `22.3` | `1.10` | `GpuAsyncH2dDma` (`4.81×`) |

## E5 Oversubscribed `8.39 GiB` `Q8_0` NVMe Paging Table (`128`-Slot `ExpertSlabCache`)

| Mode | Trace | `p50` (`ms/tok`) | `p99` (`ms/tok`) | Cache Hit | NVMe (`GiB/s`) | `Cached` Delta (`MiB`) | `zram` `pswpout` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `M3` (`io_uring` `ReadFixed`) | `zipf` | `52.1` | `115.3` | `58%` | `3.28` | `+1.4` | `0` |
| `M3` (`io_uring` `ReadFixed`) | `uniform` | `112.4` | `131.7` | `18%` | `3.28` | `+11.3` | `403` |
| `M0` (`mmap` baseline) | `zipf` | `356.2` | `1,334.9` | `0%` | — | `+3,180.0` | `382` |
| `M0` (`mmap` baseline) | `uniform` | `498.5` | `995.3` | `0%` | — | `+3,195.0` | `4,334` |
