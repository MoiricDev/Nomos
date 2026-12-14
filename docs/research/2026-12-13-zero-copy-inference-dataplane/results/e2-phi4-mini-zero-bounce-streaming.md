# Result: E2 Zero-Bounce Cold GGUF Streaming (`Phi-4-mini` `Q4_K_M` and `Q8_0`)

- **Experiment.** `E2`, [grounding-plan.md](../grounding-plan.md#e2-zero-bounce-cold-gguf-streaming-s1-through-s4), [Slice 25](../../../plans/slices/25-inference-dataplane-and-research.md).
- **Question.** On cold `4096`-byte aligned Generalized Graphics Unified Format (GGUF) v3 checkpoints (`Phi-4-mini-instruct` `Q4_K_M` at `2.32 GiB` and `Q8_0` at `3.80 GiB`), how do `S1` (`mmap`), `S2` (`O_DIRECT` + `pread`), `S3` (`O_DIRECT` + `io_uring` `ReadFixed`), and `S4` (read-only `/dev/ng0n1` `IORING_OP_URING_CMD`) compare across throughput, tail latency, Central Processing Unit (CPU) cycles per GiB, page-cache bloat, swap writeback, and Video Random Access Memory (VRAM) integrity?
- **Outcome.** Both rival hypotheses falsified (`S1` does not match `S3`, and `S4` yields negligible throughput gain over `S3` on Ext4). Across all `33` cold (`drop_caches = 3`) trials, `100` percent of streamed bytes passed on-GPU `sm_86` Parallel Thread Execution (PTX) `chunk_xor_fnv64` verification (`0` checksum mismatches) with `0` steady-state global heap allocations. `S1` (`mmap`, `nr_hugepages = 0`) plateaued at `1.95` to `1.96 GiB/s`, consumed `1,288M` to `1,300M` hardware CPU cycles per GiB, and inflated `/proc/meminfo` `Cached` by `+2.33 GiB` (`Q4_K_M`) and `+3.87 GiB` (`Q8_0`, over half of total host RAM). `S3` (`O_DIRECT` + `io_uring` `ReadFixed` into `A1a`) saturated the physical SK hynix BC711 Non-Volatile Memory Express (NVMe) ceiling at `3.32` to `3.34 GiB/s` (`+70` percent over `S1`, loading `2.49 GB` into VRAM in `0.70 s` and `4.08 GB` in `1.14 s`), cut CPU cycles by `71` to `78` percent (`284M` to `384M` cycles/GiB including host checksum hashing), and held page-cache growth to `0` to `7.1 MiB` (`0` `pswpout`). `S4` (`/dev/ng0n1` opcode `0x02`, running unprivileged via `0440` `inference` group permissions) matched `S3` at `3.33` to `3.34 GiB/s` with `13` to `29` percent lower chunk `p99` latency at `256 KiB`, confirming that Ext4 `O_DIRECT` + `io_uring` `ReadFixed` (`S3`) already reaches the flash floor without freezing raw Logical Block Address (LBA) extents.

## Context and `4 KiB` GGUF v3 Repacking

| Checkpoint | Source Bytes (`sha256` prefix) | Source Alignment / Data Offset | Repacked `.4k.gguf` Bytes | Padding Overhead | Tensors Verified (`SHA-256`) | Ext4 `fallocate` Extents |
| --- | --- | --- | --- | --- | --- | --- |
| `Phi-4-mini-instruct-Q4_K_M` | `2,491,874,272` (`88c002299140...`) | `32 B` / `8,250,976` | `2,491,887,616` (`data_offset = 8,253,440`) | `+13,344 B` (`+0.00054%`) | `196 / 196` (`0` mismatches) | `9` contiguous extents |
| `Phi-4-mini-instruct.Q8_0` | `4,084,611,040` (`26188c6050d5...`) | `32 B` / `8,250,976` | `4,084,621,312` (`data_offset = 8,253,440`) | `+10,272 B` (`+0.00025%`) | `196 / 196` (`0` mismatches) | `6` contiguous extents |

Standard upstream GGUF v3 files align their tensor section to `32` bytes (`8,250,976 mod 4096 = 1600`), which causes `EINVAL` on unbuffered `O_DIRECT` block reads. `g15-experimental repack-gguf` rewrote `general.alignment = 4096` (`UINT32`), preallocated (`fallocate`) contiguous Ext4 extents on `/dev/nvme0n1p2` (`part_start_lba = 2,099,200`, `512`-byte logical sectors), padded the data base and all `196` tensor offsets to `4096`-byte boundaries, passed `nomos_core::dataplane::validate_gguf_v3_alignment`, and verified bit-exact Secure Hash Algorithm (SHA) 256-bit tensor parity against the source files.

Every trial below flushed dirty pages (`sync`) and wrote `3` to `/proc/sys/vm/drop_caches` immediately before opening the file. `S1` ran strictly with `nr_hugepages = 0`; `S2`, `S3`, and `S4` ran against the Stage 1 winning `128 MiB` `A1a` (`HugetlbPortable`, `uring_first`) slab arena (`nr_hugepages = 128`, reset to `0` on completion) driving two non-blocking Compute Unified Device Architecture (CUDA) streams (`cuMemcpyHtoDAsync_v2` + `chunk_xor_fnv64` PTX reduction).

## End-to-End Pipeline Comparison (`S1` through `S4`)

| Pipeline and Checkpoint | Sched | Chunk / Batch | Throughput (`GiB/s`) | Wall Time (`s`) | Chunk `p50` / `p99` (`us`) | HW CPU Cycles / GiB | `Cached` Delta (`KiB`) | `pswpout` / `allocs` / Checksum Errors |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `S1` (`mmap` + `WILLNEED`), `Q4_K_M` | `scx_lavd` | `4 MiB` / `1` | `1.963` | `1.182` | `1,958` / `2,378` | `1,293.3M` | `+2,437,872` (`+2.33 GiB`) | `0` / `0` / `0` |
| `S1` (`mmap` + `WILLNEED`), `Q4_K_M` | `FIFO 50` | `4 MiB` / `1` | `1.943` | `1.194` | `1,965` / `2,299` | `1,288.4M` | `+2,433,624` (`+2.32 GiB`) | `0` / `0` / `0` |
| `S1` (`mmap` + `WILLNEED`), `Q8_0` | `scx_lavd` | `4 MiB` / `1` | `1.953` | `1.948` | `1,887` / `3,118` | `1,300.3M` | `+4,056,328` (`+3.87 GiB`) | `0` / `0` / `0` |
| `S2` (`O_DIRECT` `pread`), `Q4_K_M` | `scx_lavd` | `4 MiB` / `1` | `2.510` | `0.924` | `1,530` / `1,748` | `239.9M` | `+696` | `0` / `0` / `0` |
| `S2` (`O_DIRECT` `pread`), `Q4_K_M` | `FIFO 50` | `4 MiB` / `1` | `2.496` | `0.930` | `1,535` / `1,795` | `239.7M` | `+2,648` | `0` / `0` / `0` |
| `S2` (`O_DIRECT` `pread`), `Q8_0` | `scx_lavd` | `4 MiB` / `1` | `2.564` | `1.484` | `1,499` / `1,702` | `240.5M` | `+2,152` | `0` / `0` / `0` |
| `S3` (`io_uring` `ReadFixed`), `Q4_K_M` | `scx_lavd` | `1 MiB` / `8` | `3.330` | `0.697` | `2,260` / `2,498` | `361.2M` | `+200` | `0` / `0` / `0` |
| `S3` (`io_uring` `ReadFixed`), `Q4_K_M` | `scx_lavd` | `4 MiB` / `8` | `3.321` | `0.699` | `9,052` / `11,056` | `349.6M` | `+1,920` | `0` / `0` / `0` |
| `S3` (`io_uring` `ReadFixed`), `Q4_K_M` | `scx_lavd` | `16 MiB` / `6` | `3.315` | `0.700` | `26,600` / `28,843` | `284.4M` | `+1,892` | `0` / `0` / `0` |
| `S3` (`io_uring` `ReadFixed`), `Q8_0` | `scx_lavd` | `4 MiB` / `8` | `3.329` | `1.143` | `9,063` / `11,199` | `330.2M` | `+204` | `0` / `0` / `0` |
| `S3` (`io_uring` `ReadFixed`), `Q8_0` | `scx_lavd` | `4 MiB` / `30` | `3.334` | `1.141` | `34,745` / `38,445` | `337.3M` | `+316` | `0` / `0` / `0` |
| `S3` (`io_uring` `ReadFixed`), `Q8_0` | `FIFO 50` | `4 MiB` / `30` | `3.332` | `1.142` | `34,748` / `37,004` | `340.0M` | `+924` | `0` / `0` / `0` |
| `S4` (`/dev/ng0n1` `UringCmd80`), `Q4_K_M` | `scx_lavd` | `256 KiB` / `32` | `3.328` | `0.697` | `2,307` / `2,544` | `541.1M` | `+172` | `0` / `0` / `0` |
| `S4` (`/dev/ng0n1` `UringCmd80`), `Q4_K_M` | `scx_lavd` | `4 MiB` / `8` | `3.328` | `0.697` | `9,047` / `11,241` | `350.0M` | `+160` | `0` / `0` / `0` |
| `S4` (`/dev/ng0n1` `UringCmd80`), `Q8_0` | `scx_lavd` | `256 KiB` / `32` | `3.336` | `1.140` | `2,310` / `2,449` | `494.9M` | `+116` | `0` / `0` / `0` |
| `S4` (`/dev/ng0n1` `UringCmd80`), `Q8_0` | `scx_lavd` | `4 MiB` / `8` | `3.334` | `1.141` | `9,061` / `9,346` | `351.1M` | `+524` | `0` / `0` / `0` |
| `S4` (`/dev/ng0n1` `UringCmd80`), `Q8_0` | `FIFO 50` | `256 KiB` / `32` | `3.329` | `1.143` | `2,310` / `2,689` | `505.7M` | `+2,416` | `0` / `0` / `0` |

## `S3` Queue-Depth and Chunk-Size Sweep (`Q4_K_M`, `scx_lavd`)

| Chunk Size | `batch_depth = 1` | `batch_depth = 8` | `batch_depth = 32` (`30` at `4 MiB`) | `batch_depth = 64` |
| --- | --- | --- | --- | --- |
| `256 KiB` | not run | `2.924 GiB/s` (`p99 = 1.21 ms`, `535.5M` cyc/GiB) | `3.330 GiB/s` (`p99 = 3.59 ms`, `572.7M` cyc/GiB) | `3.342 GiB/s` (`p99 = 4.88 ms`, `567.5M` cyc/GiB) |
| `1 MiB` | `2.141 GiB/s` (`p99 = 0.62 ms`, `281.9M` cyc/GiB) | `3.330 GiB/s` (`p99 = 2.50 ms`, `361.2M` cyc/GiB) | `3.329 GiB/s` (`p99 = 11.35 ms`, `375.2M` cyc/GiB) | `3.329 GiB/s` (`p99 = 20.79 ms`, `378.8M` cyc/GiB) |
| `4 MiB` | `2.497 GiB/s` (`p99 = 1.42 ms`, `244.1M` cyc/GiB) | `3.321 GiB/s` (`p99 = 11.06 ms`, `349.6M` cyc/GiB) | `3.328 GiB/s` (`p99 = 37.14 ms`, `336.4M` cyc/GiB) | arena slot cap (`30`) |

Note that `chunk_p50_us` and `chunk_p99_us` in `S3` and `S4` measure full Submission Queue Entry (SQE) to Completion Queue Entry (CQE) residence time across all `batch_depth` chunks queued ahead in the NVMe ring (`Little's Law`: `8 x 1 MiB / 3.33 GiB/s = 2.35 ms`, matching `p50 = 2.26 ms`). Consequently, an `8 MiB` in-flight window (`1 MiB x 8` or `256 KiB x 32`) is the minimum pipeline depth required to keep all internal NAND dies of the SK hynix BC711 saturated (`3.33` to `3.34 GiB/s`, `100` percent of the [E0](e0-platform-74rc6-and-smu-floor.md) `fio` ceiling); pushing `batch_depth` beyond `8 MiB` in flight adds queue residence latency without adding bandwidth.

## Causal Analysis

1. **Why `S1` (`mmap`) burns `5.4x` more CPU cycles and drops `41` percent of NVMe bandwidth.** Every `mmap` chunk fault allocates `4 KiB` page-cache folios, inserts radix-tree (`XArray`) mappings, runs kernel page-table updates, and forces `cuMemcpyHtoDAsync_v2` onto the pageable bounce-buffer path because the file-backed mapping is neither `mlock`ed nor `cuMemHostRegister`ed. Moreover, `S1` leaves `+3.87 GiB` of cold `Q8_0` weights sitting in `Cached`. `pswpout` remained `0` during the isolated lease only because the resident inference daemon had been stopped beforehand (`MemAvailable = 6.19 GiB`); on a `7.1 GiB` node with `3 GiB` of active daemon and Key-Value (KV) state, `+3.87 GiB` of disposable page cache immediately triggers compressed-RAM (`zram`) swap reclaim.
2. **Why `S2` (`O_DIRECT` + `pread`) eliminates `81.5` percent of CPU work yet stalls at `2.51` to `2.56 GiB/s`.** Direct DMA into `A1a` `2 MiB` hugepages eliminates page-cache allocation and CUDA host staging copies (`1,300M` down to `240M` cycles/GiB, where `~200M` cycles/GiB is the intentional host-side `chunk_xor_fnv64` integrity pass). However, synchronous `pread` holds NVMe queue depth at `1`, leaving the flash controller idle across each syscall-and-H2D handoff (reproduced identically by `S3` at `batch_depth = 1`: `2.497 GiB/s`).
3. **Why `S4` (`/dev/ng0n1` passthrough) works unprivileged and matches `S3`.** Under `nix/modules/inference-dataplane.nix` (`MODE="0440"`, `GROUP="inference"` on `SUBSYSTEM=="nvme-generic"`), Linux `7.4.0-rc6` allows an unprivileged member of `inference` to open `/dev/ng0n1` `O_RDONLY` and submit read-only `NVME_URING_CMD_IO` (`opcode = 0x02`) commands via `IoUring<squeue::Entry128, cqueue::Entry32>` with `IORING_URING_CMD_FIXED` (`buf_index = 0`) and zero `CAP_SYS_ADMIN` elevation. `S4` pre-flight verified `fs_magic = 0xef53` (`EXT4_SUPER_MAGIC` -> `Satisfied`), `nsid = 1`, `part_start_lba = 2,099,200`, Maximum Data Transfer Size (`MDTS`) `256 KiB` (`16` sub-commands per `4 MiB` chunk), and byte-exact `4096`-byte `GGUF` magic canary parity at extent `0`. Bypassing Ext4 `iomap` lowered `256 KiB x 32` `p99` chunk latency from `3,586 us` (`Q4_K_M`) and `2,824 us` (`Q8_0`) in `S3` to `2,544 us` and `2,449 us` in `S4`, while total throughput remained pinned at the same `3.33` to `3.34 GiB/s` flash media ceiling.
4. **Scheduling sensitivity (`scx_lavd` versus `SCHED_FIFO` priority 50).** On an uncongested node, `scx_lavd` (`SCHED_OTHER`) and watchdog-bounded `SCHED_FIFO` priority `50` delivered identical streaming bandwidth (`3.31` to `3.33 GiB/s`) and CPU cycle efficiency.

## Negative Controls and Unchecked Boundaries

- **VRAM corruption negative control.** Flipping a single payload byte in the offline `uring-stream` verification harness increments `checksum_mismatches` and aborts `g15-experimental stage2`; all `33` live hardware runs recorded `checksum_mismatches = 0` across `104.8 GiB` of total cold NVMe-to-VRAM transfers.
- **Partition-offset and filesystem boundary controls.** `SM-DATAPLANE-001` proves omitting `part_start_lba` (`+2,099,200`) shifts reads into partition-table/EFI sectors and fails both the oracle and the `S4` `GGUF` magic canary; `SM-DATAPLANE-002` proves `nodatacow` B-tree File System (Btrfs) is rejected as `Variance(NoDataCowSnapshotCowOnce)`.
- **Unchecked.** Streaming trials ran without concurrent background CPU build load (where `SCHED_FIFO` priority `50` would be stressed) and without concurrent NVMe random writes (KV-cache spill contention).

## Decision

Per the [grounding-plan.md](../grounding-plan.md#e2-zero-bounce-cold-gguf-streaming-s1-through-s4) decision rule, **`S3` (`O_DIRECT` + `io_uring` `ReadFixed` over `fallocate`-preallocated `4096`-byte aligned files on Ext4 or XFS into a dual-registered `A1a`/`A2` slab arena, `1 MiB` to `4 MiB` chunks, `8 MiB` in-flight window)** is the recommended default architecture for future Nomos weight-streaming and KV-spill adapters. `S3` achieves `100` percent of the physical NVMe media ceiling (`3.34 GiB/s`) with near-zero page-cache footprint and full filesystem crash/rename safety, whereas `S4` (`/dev/ng*` passthrough) should remain reserved for dedicated raw NVMe namespaces where no filesystem driver exists to mutate LBA mappings beneath cached extents.
