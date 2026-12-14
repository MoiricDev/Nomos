# Grounding Plan: Zero-Copy Inference Dataplane

- **Status.** Executed, 2026-12-13. Pure domain validators (`nomos-core::dataplane`), `nix/modules/inference-dataplane.nix`, and hardware experiments `E0` through `E3` have landed with empirical records under `results/`; the `7.4-rc7` Last-Level Cache (LLC) scheduler delta remains queued.
- **Goal.** Measure the actual hardware floor for host-to-device Peripheral Component Interconnect Express (PCIe) transfer, dual-registered Direct Memory Access (DMA) buffers, cold Non-Volatile Memory Express (NVMe) to Video Random Access Memory (VRAM) model streaming, and per-token kernel submission on a constrained laptop-class accelerator node before committing any runtime adapter architecture.
- **Not the goal.** Adding `unsafe` Foreign Function Interface (FFI) bindings, vendor driver calls, or private fleet hostnames into public `Nomos`, or claiming speedups without hardware receipts.

## Architectural Boundary Under Test

[ADR 0034](../../adr/0034-inference-dataplane-and-storage-boundaries.md) separates operating system control-plane storage from inference dataplane storage because Copy-on-Write (CoW) filesystems such as the B-tree File System (Btrfs) add end-I/O checksum work on kernel worker threads and can relocate Logical Block Address (LBA) extents beneath cached File Extent Map (`FS_IOC_FIEMAP`) offsets. That argument is an architectural deduction until measured against real Ext4 and raw NVMe character namespace (`/dev/ng*`) transfers.

The same discipline applies to memory registration, I/O submission, and Graphics Processing Unit (GPU) kernel dispatch. Rather than choosing `mmap`, `O_DIRECT`, `io_uring`, static 2 MiB hugepages, or Compute Unified Device Architecture (CUDA) Graphs from folklore, each candidate mechanism is tested by an isolated private-estate binary (`development/g15-experimental`, binary `g15-experimental`) that consumes `nomos-core::dataplane` for pure validation and emits machine-readable JSON Lines (JSONL) receipts.

## Rules

- **Boundary isolation.** All hardware FFI (`libcuda.so.1`, `io_uring`, `FS_IOC_FIEMAP`, `perf_event_open`, and `/sys/kernel/ryzen_smu_drv/pm_table`) stays inside the external private-estate engine `development/g15-experimental`. Public `Nomos` stores only `#![no_std]` pure validators, secret-free NixOS modules, and sanitized result records.
- **Cold-cache honesty.** Every cold storage trial flushes dirty pages (`sync`) and drops page cache, dentries, and inodes (`/proc/sys/vm/drop_caches = 3`) before timing. Baseline `mmap` trials (`S1`) run strictly with `nr_hugepages = 0` so hugepage reservation never biases page-cache pressure.
- **Fail-closed raw passthrough.** Raw `/dev/ng*` passthrough (`S4`) compiles read-only NVMe read commands (opcode `0x02`) only, verifies `assess_dataplane_fs` returns `Satisfied`, refuses device-mapper (`dm-*`) stacks, translates `FS_IOC_FIEMAP` offsets through `translate_fiemap_extent` with the backing partition's starting sector, and verifies a 4096-byte Generalized Graphics Unified Format (GGUF) magic canary against `pread` before any timed run.
- **Byte-exact VRAM integrity.** Every streaming trial verifies 100 percent of transferred bytes inside VRAM by comparing a host-computed 64-bit checksum against a Parallel Thread Execution (PTX) reduction kernel running on the GPU.
- **Zero hot-path allocation.** Steady-state arena allocation, I/O submission, and decode launch loops assert zero calls to the global heap allocator via a counting `GlobalAlloc` wrapper.
- **Thermal and service safety.** Live benchmark windows run under an exit-trapped harness that aborts on thermal ceilings, resets `nr_hugepages` to `0`, restores block read-ahead defaults, and verifies the local inference service returns HTTP 200 before closing the run.

## Experiments in Dependency Order

| Experiment | Question | Dependency | Target Result Record |
| --- | --- | --- | --- |
| `E0` | Does Linux `7.4-rc6` boot cleanly with the open GPU kernel module, and does idle System Management Unit (SMU) fabric downclocking throttle PCIe transfer bandwidth? | None | `results/e0-platform-74rc6-and-smu-floor.md` |
| `E1` | Which host DMA arena mode (`A1a` through `A4`) succeeds under dual `io_uring` plus CUDA registration in both registration orders with zero steady-state heap allocation? | `E0` | `results/e1-dual-registered-dma-arena.md` |
| `E2` | On cold 4096-byte aligned GGUF v3 weights (`Q4_K_M` and `Q8_0`), how do `S1` (`mmap`), `S2` (`O_DIRECT` `pread`), `S3` (`io_uring` `ReadFixed`), and `S4` (`/dev/ng*` passthrough) compare across throughput, tail latency, CPU cycles per GiB, page-cache growth, and swap activity? | `E1` | `results/e2-phi4-mini-zero-bounce-streaming.md` |
| `E3` | Across a 288-launch (`32` layers by `9` operations) decode step, how much latency comes from Foreign Function Interface launch overhead versus mid-layer device-to-host synchronization stalls? | `E0` | `results/e3-phi4-mini-decode-launch-and-sync-roofline.md` |

### E0: Platform Baseline, SMU Clock Floor, and NVMe Ceiling

- **Question.** Does the pinned NixOS `linuxPackages_testing` (`7.4-rc6`) kernel boot with zero failed systemd units alongside the open GPU kernel module and SMU driver, and does Cezanne Infinity Fabric Clock (FCLK), Unified Memory Controller Clock (UCLK), and Memory Clock (MCLK) power-saving during idle GPU waits depress host-to-device PCIe bandwidth?
- **Rival hypothesis.** PCIe Gen3 x8 throughput stays constant regardless of CPU wait state, or kernel `7.4-rc6` breaks out-of-tree GPU or SMU drivers.
- **Harness.** Stage 0A verifies boot telemetry (`uname -a`, `systemctl --failed`, kernel log inspection, GPU driver link path, and active inference service). Stage 0B sweeps pinned and pageable PCIe host-to-device and device-to-host transfers from 4 KiB to 64 MiB while sampling `/sys/kernel/ryzen_smu_drv/pm_table` every 10 ms under two regimes: idle `cuEventSynchronize` waits versus maximum-performance SMU limits plus a dedicated Dynamic Random Access Memory (DRAM) keepawake thread. A companion NVMe `O_DIRECT` sweep compares `read_ahead_kb` at `1024` versus `0`.
- **Negative control.** A truncated or out-of-range SMU `pm_table` frame is rejected by `decode_smu_pm_clocks`, and pageable transfers must demonstrate lower sustained bandwidth than pinned transfers on the same PCIe link.
- **Measurements.** Boot status, failed unit count, decoded SMU clock channels (`FCLK`, `UCLK`, `MCLK`, and System-on-Chip Clock (SOCCLK)) in MHz, PCIe transfer GiB/s across buffer sizes, and NVMe `O_DIRECT` read GiB/s.
- **Decision rule.** Record the empirical PCIe and NVMe ceiling before running `E1` through `E3`. If `7.4-rc6` fails to build or boot the GPU driver, retain the rollback generation and halt downstream stages rather than guessing over broken drivers.

### E1: Dual-Registered DMA Arena Matrix

- **Question.** Can one fixed-chunk lock-free bitset-slab arena implementing `std::alloc::Allocator` be registered simultaneously with `io_uring::register_buffers` and `cuMemHostRegister` without kernel page-pinning conflicts (`EINVAL`, `EFAULT`, or `ENOMEM`), and does registration order (`io_uring` first versus CUDA first) change the outcome?
- **Rival hypothesis.** Static 2 MiB hugetlb pages (`MAP_HUGETLB`) or `CU_MEMHOSTREGISTER_DEVICEMAP` fail dual pinning under the Linux 7.4 memory manager, forcing either Transparent Huge Pages (THP) plus `mlock` (`A2`) or CUDA-owned host allocations (`A3`).
- **Harness.** `g15-experimental stage1` compacts memory, reserves 128 static 2 MiB hugepages with strict read-back verification, and tests five arena modes in both registration orders: `A1a` (`MAP_HUGETLB` with `PORTABLE`), `A1b` (`MAP_HUGETLB` with `PORTABLE | DEVICEMAP`), `A2` (`MADV_HUGEPAGE` plus `mlock`), `A3` (`cuMemHostAlloc` plus `io_uring::register_buffers`), and `A4` (pageable heap control). Each mode records independent `io_uring` and CUDA return codes and verifies zero steady-state allocations under `CountingSystemAlloc`.
- **Negative control.** Requesting an arena chunk larger than slab capacity returns a typed allocation failure without panicking, and `A4` establishes the non-registered pageable baseline.
- **Measurements.** Exact `io_uring` errno, exact CUDA driver return code, registration order parity, reservation latency, and steady-state `global_allocs` count (target `0`).
- **Decision rule.** Select the lowest-overhead arena mode that passes both registrations cleanly with zero steady-state heap allocations as the host buffer pool for `E2`. Record every failing mode with its exact kernel or driver error code rather than hiding failures.

### E2: Zero-Bounce Cold GGUF Streaming (S1 through S4)

- **Question.** When streaming 4096-byte aligned GGUF v3 checkpoints (`Phi-4-mini` `Q4_K_M` at 2.49 GiB and `Q8_0` at 4.08 GiB) from cold NVMe storage into GPU VRAM via two-stream ping-pong transfers, how much CPU cost, tail latency, page-cache bloat, and compressed swap (`zram`) writeback do `O_DIRECT`, `io_uring` `ReadFixed`, and read-only `/dev/ng*` passthrough remove relative to `mmap`?
- **Rival hypothesis.** Kernel page-cache readahead under `mmap` (`S1`) matches or beats `O_DIRECT` + `io_uring` (`S3`), or `/dev/ng*` passthrough (`S4`) adds implementation risk without measurable gain over `S3` on Ext4.
- **Harness.** First, `g15-experimental repack-gguf` preallocates (`fallocate`) 4096-byte aligned `.4k.gguf` copies, validates layout with `validate_gguf_v3_alignment`, and checks bit-exact per-tensor parity using the Secure Hash Algorithm (SHA) 256-bit digest against the source checkpoints. Then `g15-experimental stage2` executes cold trials across `S1` (`mmap` + `MADV_WILLNEED` with `nr_hugepages = 0`), `S2` (`O_DIRECT` + `pread`), `S3` (`O_DIRECT` + `io_uring` `ReadFixed` sweeping batch depths `{1, 8, 32, 64}` and chunk sizes `{256 KiB, 1 MiB, 4 MiB, 16 MiB}`), and `S4` (read-only `/dev/ng*` `IORING_OP_URING_CMD` with opcode `0x02`), each tested under `SCHED_OTHER` and watchdog-bounded `SCHED_FIFO` priority 50.
- **Negative control.** Passing an unaligned GGUF offset fails `validate_gguf_v3_alignment`; omitting `part_start_sectors` fails `SM-DATAPLANE-001` and fails the `S4` 4096-byte GGUF magic canary; any corrupted byte in VRAM fails host-versus-GPU checksum equality.
- **Measurements.** Wall-clock cold stream throughput (GiB/s), chunk p50/p95/p99 latency, hardware CPU cycles per GiB (`perf_event_open` with thread CPU-time fallback), `/proc/meminfo` `Cached` delta, `/proc/vmstat` `pswpin`/`pswpout`/`pgmajfault` deltas, `global_allocs`, and VRAM checksum mismatch count (target `0`).
- **Decision rule.** Adopt `S3` or `S4` for future Nomos dataplane adapter designs only if cold streaming meets or approaches the `E0` NVMe ceiling while keeping page-cache growth and `zram` `pswpout` near zero with zero checksum mismatches. If `S4` yields negligible improvement over `S3` on Ext4, keep filesystem-level `O_DIRECT` + `io_uring` `ReadFixed` and avoid raw character-device privilege complexity.

### E3: Decode-Step Kernel Launch and Synchronization Roofline

- **Question.** For a `32`-layer model executing `9` kernels per layer (`288` launches per decode step), is host-side decode latency dominated by per-launch FFI and wrapper overhead (`G1` versus `G2` versus `G3`), or by mid-layer device-to-host scalar readback and stream synchronization stalls (`G4` versus `G4b`)?
- **Rival hypothesis.** Switching Rust GPU bindings or capturing CUDA Graphs (`G2`) accounts for most decode overhead, whereas occasional synchronous scalar readbacks are cheap.
- **Harness.** `g15-experimental stage3` executes `288` invocations of an embedded `sm_86` PTX vector micro-kernel (`d_model = 3072`) reading `(token_id, pos, kv_block)` from a pre-allocated device metadata buffer under five modes: `G1` (thin `cuLaunchKernel` loop plus one end-of-step sync), `G2` (captured 288-node `CUgraphExec` with in-place metadata update and single `cuGraphLaunch`), `G3` (simulated per-call `cuCtxGetCurrent` plus per-buffer event create/record/destroy overhead), `G4` (fully asynchronous pipeline), and `G4b` (the same `288` launches with `32` mid-layer 4-byte device-to-host readbacks plus `cuStreamSynchronize` stalls). `G5` probes whether `cutile-rs` resolves and builds on Rust `1.100.1` and the host CUDA toolkit, recording a truthful `viable` or `blocked` verdict.
- **Negative control.** Steady-state decode loops must record zero `GlobalAlloc` calls, and `G4b` provides the explicit synchronization-drain contrast against `G4`.
- **Measurements.** Step latency median, p95, p99, and max in microseconds; host CPU microseconds per step; scheduling policy comparison (`SCHED_OTHER` versus `SCHED_FIFO`); `global_allocs`; and `G5` toolchain viability status.
- **Decision rule.** Quantify both the launch-wrapper floor (`G3 - G1`, `G1 - G2`) and the pipeline-drain penalty (`G4b - G4`) in microseconds per token so downstream runtime optimization targets the larger measured bottleneck first.

## Deferred Follow-Up

- **Last-Level Cache (LLC) scheduler delta on Linux `7.4-rc7`.** Any comparison between Linux `7.4-rc6` and `7.4-rc7` LLC scheduling behavior stays explicitly unchecked in this grounding wave until `7.4-rc7` enters the pinned NixOS kernel channel and receives its own receipt.
