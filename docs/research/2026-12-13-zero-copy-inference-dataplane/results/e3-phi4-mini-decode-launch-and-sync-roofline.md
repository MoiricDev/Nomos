# Result: E3 `Phi-4-mini` Decode-Step Launch and Synchronization Roofline

- **Experiment.** `E3`, [grounding-plan.md](../grounding-plan.md#e3-decode-step-kernel-launch-and-synchronization-roofline), [Slice 25](../../../plans/slices/25-inference-dataplane-and-research.md).
- **Question.** Across a `288`-launch (`32` layers by `9` operations, `d_model = 3072`) autoregressive decode step, how much host-side latency comes from Compute Unified Device Architecture (CUDA) Foreign Function Interface (FFI) and Rust wrapper overhead (`G1`, `G2`, `G3`, `G3b`), how much comes from mid-layer device-to-host (`DtoH`) scalar readback and stream synchronization stalls (`G4` versus `G4b`), how does that sum compare against the `barb-burn` Phase G decode deficit, and is `cutile-rs` viable on pinned Rust `1.100.1` + CUDA `13.5` (`G5`)?
- **Outcome.** Measured across `200` steady-state steps per variant (`0` global heap allocations verified across all `12` GPU runs, identical deterministic output `13.695675` across `G1` through `G4b`):
  1. **Launch floor (`G1` versus `G2`).** `288` raw `cuLaunchKernel` calls (`G1`) take `468.9 us` median (`1,628 ns`/launch); a pre-captured `288`-node `CUgraphExec` (`G2`) cuts the step floor to `252.2 us` (`875.7 ns`/node, `1.86x` speedup, saving `216.7 us`/token).
  2. **Rust wrapper tax (`G3` and `G3b`).** Simulating per-launch `cuCtxGetCurrent` + transient event create/record/destroy (`G3`) adds `+115.8 us`/token (`+402.0 ns`/launch), while `cudarc 0.19.10`'s persistent slice-event tracking (`cuCtxGetCurrent` + `2x cuStreamWaitEvent` + `2x cuEventRecord`, `G3b`) adds `+144.9 us`/token (`+503.2 ns`/launch, `613.8 us` total).
  3. **Mid-layer `DtoH` synchronization stall (`G4` versus `G4b`).** Enqueuing `32` asynchronous `4`-byte `cuMemcpyDtoHAsync_v2` copies without mid-layer syncs (`G4`) costs `524.2 us` (`+55.4 us` over `G1`). Adding `32` mid-layer `cuStreamSynchronize` drains (`G4b`) raises median step time to `619.0 us` (`+94.7 us` pure drain penalty, `2.96 us`/sync) and spikes `p99` under `SCHED_OTHER` (`scx_lavd`) to `801.2 us` (`+243.8 us` tail jitter; tightened to `667.7 us` under `SCHED_FIFO` priority `50`).
  4. **Verdict on the `barb-burn` Phase G gap.** Even combining `cudarc` slice-event tracking (`+144.9 us`), raw launch overhead relative to CUDA Graphs (`+216.7 us`), and `32` synchronous mid-layer drains (`+94.7 us` median, `+243.8 us` `p99`, plus up to `~470 us` of lost host-GPU launch overlap when kernels are heavy) accounts for **`0.46` to `0.85 ms`/token** in total. Any multi-millisecond per-token deficit in `barb-burn` Phase G beyond `~0.85 ms`/token cannot be closed by swapping `cudarc` FFI bindings alone; it resides in GPU kernel Graphics Double Data Rate 6 (GDDR6) bandwidth utilization, intermediate tensor materializations, or dynamic dispatch overhead, plus eliminating mid-layer host readbacks so CUDA Graphs (`G2`) become capturable.
  5. **`G5` (`cutile-rs` viability).** **Blocked** on zero-toolchain edge appliances: `cutile-rs` is absent from `crates.io`, and while NVIDIA's official `cutile 0.5.1` crate (`https://github.com/NVIDIA/cuda-rust`, Minimum Supported Rust Version (MSRV) `1.89`, compatible with Rust `1.100.1` and Ampere `sm_86` at Tile Intermediate Representation (IR) `>= 13.2`) exists upstream, its required runtime Just-In-Time (JIT) compiler binary `tileiras` is absent on driver-only NixOS edge nodes.

## Context

| Field | Value |
| --- | --- |
| Device and driver | NVIDIA GeForce RTX 3050 Ti Laptop Graphics Processing Unit (GPU) (`sm_86`, `1695 MHz` locked graphics clock, `6001 MHz` memory clock, `P0` state), Open Kernel Module `620.85.02` (`libcuda.so.1` driver `13050`) |
| Workload geometry | `Phi-4-mini` decode topology: `32` transformer layers $\times$ `9` kernel launches/layer = `288` launches/step over `d_model = 3072` (`12 KiB` ping-pong activation vectors `d_a`, `d_b` + `12`-byte device metadata `[token_id, pos, kv_block]` updated asynchronously each step via `cuMemcpyHtoDAsync_v2`) |
| Sample size | `20` warmup steps followed by `200` timed steps (`57,600` kernel launches per variant), pinned to core `0`, compared across `SCHED_OTHER` (`scx_lavd`) and `SCHED_FIFO` priority `50` |
| Estate receipts | `runs/stage3_roofline.jsonl`, `runs/phase_c_meta.log` |

## Stage 3 Roofline Matrix (`288` Launches per Step)

| Variant | Mechanism | Sched | Wall Median (`us`) | Wall `p95` / `p99` (`us`) | Wall Max (`us`) | Host CPU Median (`us`) | Per-Launch Median (`ns`) | Delta vs `G1` (`us`) | `global_allocs` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `G2_CudaGraph` | `12 B` `HtoDAsync` + `1x cuGraphLaunch` (`288` nodes) + `1x` sync | `scx_lavd` | `252.19` | `252.75` / `254.91` | `259.27` | `252.30` | `875.7` | `-216.67` (`1.86x`) | `0` |
| `G2_CudaGraph` | `12 B` `HtoDAsync` + `1x cuGraphLaunch` (`288` nodes) + `1x` sync | `FIFO 50` | `251.48` | `251.94` / `255.57` | `259.18` | `251.59` | `873.2` | `-214.61` (`1.85x`) | `0` |
| `G1_ThinFfi` | `12 B` `HtoDAsync` + `288x cuLaunchKernel` + `1x` sync | `scx_lavd` | `468.86` | `484.19` / `492.47` | `506.18` | `469.06` | `1,628.0` | baseline | `0` |
| `G1_ThinFfi` | `12 B` `HtoDAsync` + `288x cuLaunchKernel` + `1x` sync | `FIFO 50` | `466.10` | `482.59` / `497.49` | `513.19` | `466.02` | `1,618.4` | baseline | `0` |
| `G4_AsyncPipeline` | `G1` + `32x` async `4 B` `DtoH` (zero mid-layer syncs) | `scx_lavd` | `524.25` | `541.83` / `557.37` | `566.07` | `524.31` | `1,820.3` | `+55.38` | `0` |
| `G4_AsyncPipeline` | `G1` + `32x` async `4 B` `DtoH` (zero mid-layer syncs) | `FIFO 50` | `523.46` | `535.99` / `543.89` | `559.97` | `523.00` | `1,817.6` | `+57.37` | `0` |
| `G3_CudarcOverhead` | `G1` + `288x` (`cuCtxGetCurrent` + event create/record/destroy) | `scx_lavd` | `584.65` | `596.27` / `600.87` | `611.21` | `584.38` | `2,030.0` | `+115.79` | `0` |
| `G3_CudarcOverhead` | `G1` + `288x` (`cuCtxGetCurrent` + event create/record/destroy) | `FIFO 50` | `584.64` | `598.50` / `732.03` | `755.63` | `584.60` | `2,030.0` | `+118.54` | `0` |
| `G3b_CudarcSliceEventTrack` | `G1` + `288x` (`cuCtxGetCurrent` + `2x WaitEvent` + `2x EventRecord`) | `scx_lavd` | `613.78` | `626.53` / `635.70` | `640.86` | `613.60` | `2,131.2` | `+144.91` | `0` |
| `G3b_CudarcSliceEventTrack` | `G1` + `288x` (`cuCtxGetCurrent` + `2x WaitEvent` + `2x EventRecord`) | `FIFO 50` | `603.42` | `614.24` / `619.20` | `624.95` | `603.42` | `2,095.2` | `+137.32` | `0` |
| `G4b_MidLayerDtoHSync` | `G4` + `32x` mid-layer `cuStreamSynchronize` drains | `scx_lavd` | `618.97` | `637.33` / `801.21` | `820.07` | `618.51` | `2,149.2` | `+150.11` (`+94.73` vs `G4`) | `0` |
| `G4b_MidLayerDtoHSync` | `G4` + `32x` mid-layer `cuStreamSynchronize` drains | `FIFO 50` | `615.19` | `648.92` / `667.73` | `1,175.12` | `614.56` | `2,136.1` | `+149.09` (`+91.72` vs `G4`) | `0` |

`G2` one-time graph capture took `233.0 us` (`262.7 us` under `FIFO 50`) and `cuGraphInstantiate` took `587.2 us` (`672.7 us` under `FIFO 50`), amortizing its `820.2 us` setup cost in fewer than `4` generated tokens (`820.2 / 216.7 = 3.79` steps).

## Decomposing the `barb-burn` Phase G Decode Gap

In a `Phi-4-mini` `Q4_K_M` (`2.49 GB`) decode step on an RTX 3050 Ti Laptop GPU (`192 GB/s` peak GDDR6 bandwidth), streaming the quantized weights once sets a physical memory-bandwidth floor near `2.49 GB / 192 GB/s = 12.97 ms`/token. That corresponds to `~77` tokens/s at `100` percent bus utilization, or `15` to `17 ms`/token at `75` to `85` percent effective bandwidth. Comparing `E3`'s isolated micro-kernel launch numbers against that budget separates two distinct effects:

1. **Direct host FFI and wrapper cost is sub-millisecond (`0.36 ms`/token total).** Moving from `cudarc 0.19.10`'s per-slice event-fenced dispatch (`G3b`, `613.8 us`) to raw `cuLaunchKernel` (`G1`, `468.9 us`) saves `144.9 us`/token, and collapsing all `288` launches into a single `CUgraphExec` (`G2`, `252.2 us`) saves another `216.7 us`/token (`361.6 us` = `0.36 ms`/token combined). Furthermore, when GPU kernels are asynchronous and heavy (`~13` to `16 ms` total GPU execution), `469` to `614 us` of host launch push overlaps behind Layer `0`–`2` GPU execution so long as nothing drains the stream mid-step.
2. **Mid-layer `DtoH` synchronization destroys host-GPU overlap and blocks CUDA Graph capture.** In `G4b`, `32` mid-layer `cuStreamSynchronize` calls add `+94.7 us` median (`+243.8 us` `p99` under `scx_lavd`) even on near-empty micro-kernels (`2.96 us` Peripheral Component Interconnect Express (PCIe) and interrupt round-trip per sync). When interleaved with full-weight General Matrix-Vector (`GEMV`) layers, each mid-layer `DtoH` stall forces the GPU command queue completely empty before the host thread wakes up (`15` to `20 us` of host dispatch exposed serially per layer $\times 32 \approx 0.48` to `0.64 ms`/token of lost pipeline overlap) **and** makes `cuStreamBeginCapture` illegal, forfeiting `G2` (`CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED`).
3. **Implication for `barb-burn` Phase G.** Eliminating mid-layer host scalar readbacks (for example, shape/metadata reads, dynamic stopping-criterion checks, or per-layer scalar scale copies) and capturing the decode step as a single `CUgraphExec` with in-place device-buffer metadata updates (`G2`) is necessary to remove `~0.5` to `0.85 ms`/token of launch/wakeup serialization and `p99` scheduler jitter (`801.2 us` down to `254.9 us`). However, any remaining multi-millisecond gap in `barb-burn` Phase G above `~0.85 ms`/token is **not** `libcuda` FFI overhead; it must be attacked inside the GPU kernels (quantized weight dequantization fused into `GEMV`, FlashDecoding KV-cache reads, and eliminating intermediate global-VRAM tensor writes between sub-layer elementwise ops, which also shrinks launch count below `288`).

## `G5`: `cutile-rs` Toolchain Viability Audit

`g15-experimental stage3` audited both crate resolution and host runtime prerequisites for `cutile-rs` (`G5_CutileRsViability`):

- **Crate registry fact.** No crate named `cutile-rs` exists on `crates.io` (`crates_io_cutile_rs_exists = false`). The upstream NVIDIA Rust Tile IR binding is published as `cutile` (`0.5.1`, repository `https://github.com/NVIDIA/cuda-rust`, MSRV `1.89`, compatible with pinned Rust `1.100.1`).
- **Architecture support.** `cutile 0.5.1` supports Ampere `sm_86` starting with Tile IR `13.2` (CUDA `13.5` recommended), which matches the node's OpenRM `620.85.02` / CUDA `13.5` driver (`driver_version = 13050`).
- **Appliance blocker (`status = "blocked"`).** `cutile` compiles Tile IR kernels at runtime by invoking the `tileiras` assembler binary from a locally installed CUDA `13.2+` toolkit (`tileiras_path = null`, `cuda_toolkit_path = null` on the edge node). Shipping a multi-gigabyte CUDA compiler toolkit onto constrained edge cells violates the minimal-appliance footprint of [ADR 0032](../../../adr/0032-nixos-26-11-appliance-archetypes.md). Until `tileiras` compilation is executed ahead-of-time during cloud-offloaded Nix builds to emit standalone PTX or CUBIN artifacts, `cutile` remains blocked on target appliances, whereas pre-compiled PTX (`cuModuleLoadData` via `libcuda.so.1`) runs with zero toolkit dependencies.

## Negative Controls and Unchecked Boundaries

- **Zero-allocation gate.** All `12` GPU roofline runs (`2,400` measured steps, `691,200` total kernel launches) recorded `alloc_count = 0`, `dealloc_count = 0`, `alloc_bytes = 0` under `CountingSystemAlloc`.
- **Numerical equivalence across dispatch modes.** `G1`, `G2`, `G3`, `G3b`, `G4`, and `G4b` produced the exact same post-`220`-step `f32` activation value (`13.695674896240234`), verifying that `CUgraphExec` replay with async `12`-byte device metadata updates executes the identical `288`-op dependency chain as eager FFI loops.
- **Unchecked.** `E3` isolates dispatch and synchronization overhead using `12 KiB` L2-resident vectors; full `2.49 GB` `Q4_K_M` fused-`GEMV` + FlashDecoding kernel bandwidth efficiency belongs to the inference engine's kernel benchmarks rather than host dataplane verification.

## Decision

1. **Eliminate mid-layer `DtoH` syncs first, then adopt `CUgraphExec` (`G2`) with device-resident step metadata.** An async `12`-byte `[token_id, pos, kv_block]` device update followed by `cuGraphLaunch` delivers a `252.2 us` median / `254.9 us` `p99` host floor (`0` heap allocations) without requiring `SCHED_FIFO` privileges (`scx_lavd` matches `FIFO 50` within `0.7 us`).
2. **Keep `SCHED_FIFO` optional.** Real-time priority (`LimitRTPRIO=99`) materially helped only `G4b` (`p99` `801.2` -> `667.7 us`), which is an anti-pattern (`32` blocking mid-layer syncs) that an async or graph-captured runtime removes outright.
3. **Defer `cutile 0.5.1` on edge cells** unless `tileiras` ahead-of-time CUBIN/PTX emission is wired into cloud-offloaded Nix derivations.
