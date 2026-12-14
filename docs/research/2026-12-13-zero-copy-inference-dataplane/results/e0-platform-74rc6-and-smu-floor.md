# Result: E0 Platform Baseline, SMU Fabric Floor, and NVMe Ceiling

- **Experiment.** `E0`, [grounding-plan.md](../grounding-plan.md#e0-platform-baseline-smu-clock-floor-and-nvme-ceiling), [Slice 25](../../../plans/slices/25-inference-dataplane-and-research.md).
- **Question.** Does Linux `7.4.0-rc6` boot cleanly with the open Graphics Processing Unit (GPU) kernel module and System Management Unit (SMU) driver, and does idle Cezanne fabric downclocking depress host-to-device Peripheral Component Interconnect Express (PCIe) bandwidth?
- **Outcome.** Confirmed with a size-dependent split. Linux `7.4.0-rc6` booted cleanly with zero failed systemd units, preserving the `7.4.0-rc3` rollback generation while loading `nvidia-open 620.85.02` and `ryzen_smu_drv 0.1.7` (`pm_table` version `0x00400005`, `2372` bytes). Idle fabric sleep depresses small-burst (`4 KiB` to `64 KiB`) pinned transfers by `1.3x` to `2.8x`, because Infinity Fabric Clock (`FCLK`) and Unified Memory Controller Clock (`UCLK`) drop to `1209.7 MHz` (`SOCCLK` `400.0` to `439.4 MHz`) between short waits. By contrast, transfers of `256 KiB` and above wake the fabric to its `1600.0 MHz` `1:1:1` ceiling automatically, converging at `6.68 GB/s` (`6.22 GiB/s`) host-to-device and `6.59 GB/s` (`6.14 GiB/s`) device-to-host with or without a Dynamic Random Access Memory (DRAM) keepawake thread. Meanwhile, the SK hynix BC711 Non-Volatile Memory Express (NVMe) drive saturates `O_DIRECT` reads at `3.32` to `3.34 GiB/s` (`3.57` to `3.58 GB/s`), invariant to block `read_ahead_kb`.

## Context

| Field | Value |
| --- | --- |
| Host platform | AMD Ryzen 7 5800H (Cezanne, 8 cores / 16 threads, `7.1 GiB` usable RAM), NVIDIA GeForce RTX 3050 Ti Laptop GPU (Ampere `sm_86`, `4096 MiB` Video Random Access Memory (VRAM), PCIe Gen3 x8), SK hynix BC711 `512 GB` NVMe drive (firmware `41002131`) |
| Operating system | NixOS `26.11`, Linux `7.4.0-rc6` (`PREEMPT_DYNAMIC`), `iommu=pt`, `transparent_hugepage=madvise`, `scx_lavd` scheduler (`Auto`), `glibc 2.44` |
| Drivers and limits | NVIDIA Open Kernel Module `620.85.02` (Compute Unified Device Architecture (CUDA) user-mode driver `13.5` / `13050`), `ryzen_smu_drv 0.1.7` (SMU firmware `64.73.0`), `LimitMEMLOCK=infinity`, `LimitRTPRIO=99`, `/dev/ng0n1` mode `0440` (`inference` group) |
| Harness | `development/g15-experimental` (`g15-experimental smu-dump` and `g15-experimental stage0b`, Rust `1.100.1`, `-C target-cpu=znver3`) plus `fio` (`ioengine=io_uring`, `direct=1`) |
| Estate receipts | `runs/stage0a_boot.json`, `runs/stage0b_smu_dump.jsonl`, `runs/stage0b_baseline.jsonl`, `runs/stage0b_ryzenadj_maxperf.jsonl`, `runs/stage0b_bc711_fio_ra1024.json`, `runs/stage0b_bc711_fio_ra0.json` |

## Stage 0A: Boot, Rollback, and Checksum Parity

Activating the `7.4.0-rc6` system profile via `switch-to-configuration boot` preserved the `7.4.0-rc3` boot entry for deterministic rollback ([ADR 0030](../../../adr/0030-nix-generation-and-bootspec-rollback.md)) and reconnected over Ethernet in `25` seconds. `systemctl --failed` reported `0` failed units, kernel logs recorded zero out-of-memory events and `16/0/0` NVMe `default/read/poll` queues, and Input-Output Memory Management Unit (IOMMU) passthrough (`iommu=pt`) initialized cleanly. Default boot hugepage reservation remained `nr_hugepages = 0` per [ADR 0034](../../../adr/0034-inference-dataplane-and-storage-boundaries.md).

Before running timing sweeps, `g15-experimental stage0b` executed a live host-versus-GPU checksum self-test comparing `uring_stream::chunk_xor_fnv64` against the embedded `sm_86` Parallel Thread Execution (PTX) `chunk_xor_fnv64` reduction kernel. All three boundary shapes matched bit-for-bit: `64 KiB` aligned (`0x5ff29cdde180c339`), `4099 B` unaligned tail (`0xbcee87a9e8814a9a`), and `0 B` empty payload.

## Cezanne SMU `0x00400005` Clock Channel Discovery

A prior heuristic offset tuple (`[0x0070, 0x0078, 0x0080, 0x0068]`, carried from desktop Zen tables) was tested first against `/sys/kernel/ryzen_smu_drv/pm_table` (`2372` bytes, `593` `f32` words). Those offsets hold near-zero power/current floats on mobile Cezanne `0x00400005`, so `nomos_core::dataplane::decode_smu_pm_clocks` rejected all `101` idle and `70` active frames with `SmuClockError::InvalidClockReading` rather than fabricating out-of-range frequencies.

Scanning all `593` `f32` channels in `[200.0, 3000.0]` MHz across idle waits, core-7 strided `32 MiB` DRAM keepawake (exceeding Cezanne's `16 MiB` L3 cache), and `ryzenadj --max-performance` DMA sweeps exposed the actual Cezanne `0x00400005` clock map:

| Byte Offset (Word) | Role in Cezanne `0x00400005` | Quiet Idle (MHz) | Sweep Onset (MHz) | Sustained DMA / Keepawake (MHz) |
| --- | --- | --- | --- | --- |
| `0x0148` (`82`) / `0x014C` (`83`) | `FCLK` P0 ceiling / min floor | `1600.0` / `400.0` | `1600.0` / `400.0` | `1600.0` / `400.0` |
| `0x0158` (`86`) / `0x015C` (`87`) | `UCLK` P0 ceiling / min floor | `1600.0` / `400.0` | `1600.0` / `400.0` | `1600.0` / `400.0` |
| `0x0168` (`90`) / `0x016C` (`91`) | Memory Clock (`MCLK`) P0 / min floor | `1600.0` / `800.0` | `1600.0` / `800.0` | `1600.0` / `800.0` |
| `0x0664` (`409`) / `0x068C` (`419`) | Live target / effective `FCLK` | `1209.7` / `1209.3` | `1474.6`–`1485.7` | `1600.0` / `1600.0` |
| `0x0668` (`410`) / `0x0690` (`420`) | Live target / effective `UCLK` | `1209.7` / `1209.3` | `1474.6`–`1485.7` | `1600.0` / `1600.0` |
| `0x066C` (`411`) / `0x0694` (`421`) | Live target / effective `MCLK` | `1339.8` / `1434.6` | `1516.4`–`1523.8` | `1600.0` / `1600.0` |
| `0x067C` (`415`) / `0x06A4` (`425`) | Live target / effective System-on-Chip Clock (`SOCCLK`) | `439.3` / `439.4` | `400.0`–`432.8` | `866.7` / `866.7` |

Words `429` through `484` (`0x06B4` to `0x0790`) store static Dynamic Power Management (DPM) frequency ladders (for example, `SOCCLK` states `866.7` down to `400.0 MHz` at words `453` to `460`), confirming the identification of `[0x0664, 0x0668, 0x066C, 0x067C]` as Cezanne's live `[FCLK, UCLK, MCLK, SOCCLK]` tuple.

## Stage 0B: PCIe Gen3 x8 Transfer Sweep

Throughput values below report GPU CUDA event median decimal `GB/s` (with host wall-clock median `GB/s` in parentheses, including driver submission and `cuEventSynchronize` wakeup). `1 GiB/s` equals `1.07374 GB/s`.

| Size | Pinned H2D Idle | Pinned H2D Keepawake (`ryzenadj`) | Pinned D2H Idle | Pinned D2H Keepawake (`ryzenadj`) | Pageable H2D Idle | Pageable D2H Idle | Pageable D2H Keepawake |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `4 KiB` | `0.41` (`0.16`) | `0.92` / `1.12` (`0.39` / `0.49`) | `1.02` (`0.23`) | `1.44` / `1.45` (`0.55` / `0.55`) | `0.50` (`0.17`) | `0.26` (`0.13`) | `0.62` / `0.63` (`0.37`) |
| `16 KiB` | `1.57` (`0.63`) | `2.61` / `2.99` (`1.31` / `1.61`) | `1.88` (`0.67`) | `3.48` / `3.51` (`1.79` / `1.78`) | `1.07` (`0.48`) | `0.85` (`0.47`) | `1.63` / `1.71` (`1.15`) |
| `64 KiB` | `3.86` (`1.98`) | `4.83` / `5.11` (`3.35` / `3.73`) | `4.09` (`2.05`) | `5.40` / `5.40` (`3.91` / `3.92`) | `4.27` (`2.34`) | `1.95` (`1.44`) | `2.37` / `2.38` (`2.04`) |
| `256 KiB` | `6.15` (`5.49`) | `6.05` / `6.20` (`5.31` / `5.56`) | `6.17` (`5.50`) | `6.25` / `6.25` (`5.59` / `5.63`) | `4.11` (`3.79`) | `3.34` (`3.08`) | `3.44` / `3.45` (`3.25`) |
| `1 MiB` | `6.56` (`6.36`) | `6.51` / `6.55` (`6.27` / `6.36`) | `6.46` (`6.22`) | `6.50` / `6.48` (`6.30` / `6.28`) | `4.97` (`4.86`) | `3.86` (`3.78`) | `3.84` / `3.82` (`3.75`) |
| `4 MiB` | `6.66` (`6.61`) | `6.66` / `6.64` (`6.60` / `6.58`) | `6.56` (`6.50`) | `6.57` / `6.57` (`6.52` / `6.52`) | `6.12` (`6.08`) | `5.03` (`4.99`) | `5.05` / `5.06` (`5.03`) |
| `16 MiB` | `6.68` (`6.67`) | `6.68` / `6.68` (`6.67` / `6.67`) | `6.59` (`6.58`) | `6.59` / `6.59` (`6.58` / `6.58`) | `6.42` (`6.41`) | `5.42` (`5.41`) | `5.47` / `5.51` (`5.50`) |
| `64 MiB` | `6.68` (`6.68`) | `6.68` / `6.68` (`6.68` / `6.68`) | `6.59` (`6.59`) | `6.59` / `6.59` (`6.59` / `6.59`) | `6.52` (`6.52`) | `5.58` (`5.58`) | `5.60` / `5.67` (`5.67`) |

Two physical mechanisms govern these curves:

- **Small-transfer C-state and fabric wakeup penalty (`<= 64 KiB`).** When `cuEventSynchronize` sleeps across quiet intervals, a `4 KiB` pinned host-to-device copy takes `10.08 us` on the GPU timer (`26.26 us` wall time). Keeping core 7 active in DRAM cuts GPU transfer time to `4.45 us` (`10.48 us` wall, and `8.44 us` wall under `ryzenadj --max-performance`), raising `4 KiB` to `64 KiB` throughput by `1.25x` to `2.76x`.
- **Self-sustaining DMA fabric promotion (`>= 256 KiB`).** Once a Direct Memory Access (DMA) burst spans `256 KiB` (`>= 42 us` on the PCIe link), root-complex memory traffic holds `FCLK`, `UCLK`, and `MCLK` at `1600.0 MHz`. Pinned `64 MiB` transfers saturate the PCIe Gen3 x8 payload ceiling at `6.68 GB/s` (`6.22 GiB/s`, `84.8` percent of the `7.877 GB/s` raw physical link rate) with zero difference (`< 0.02` percent) between idle synchronization, core-7 keepawake, and `ryzenadj --max-performance`.
- **Pageable bounce-buffer loss (negative control).** Unpinned `64 MiB` transfers force the CUDA driver through internal staging buffers, costing `2.4` percent on host-to-device (`6.52` versus `6.68 GB/s`) and `14.0` to `21.4` percent on device-to-host (`5.18` to `5.67 GB/s` versus `6.59 GB/s`) where CPU cacheline writes bottleneck DRAM.

## Stage 0B: NVMe `O_DIRECT` Storage Floor

Unbuffered `fio` sequential reads (`ioengine=io_uring`, `direct=1`) over the Ext4 dataplane partition on the SK hynix BC711 NVMe drive established the physical media ceiling:

| Block Size and Queue Depth | `read_ahead_kb = 1024` | `read_ahead_kb = 0` | Median / p99 Completion Latency | CPU (`usr` / `sys`) |
| --- | --- | --- | --- | --- |
| `256 KiB`, `iodepth = 32` | `3.321 GiB/s` (`3.566 GB/s`, `13,605` Input/Output Operations Per Second (IOPS)) | `3.336 GiB/s` (`3.582 GB/s`, `13,664` IOPS) | `2.31 ms` / `3.98`–`4.01 ms` | `0.73%` / `7.46%` |
| `4 MiB`, `iodepth = 16` | `3.332 GiB/s` (`3.578 GB/s`, `852.9` IOPS) | `3.329 GiB/s` (`3.574 GB/s`, `852.1` IOPS) | `37.49 ms` / `64.75`–`65.27 ms` | `0.13%` / `6.51%` |

Because `O_DIRECT` bypasses the Virtual File System (VFS) page-cache readahead window, toggling `queue/read_ahead_kb` between `1024` and `0` changed throughput by less than `0.45` percent. Because the NVMe ceiling (`3.34 GiB/s`) sits at `53.7` percent of the pinned PCIe Gen3 x8 host-to-device ceiling (`6.22 GiB/s`), NVMe flash throughput is the physical bottleneck for cold model loading on this class of node.

## Negative Controls and Unchecked Boundaries

- **SMU range rejection.** `decode_smu_pm_clocks` rejected all `171` frames queried at the mismatched desktop offsets `[0x0070, 0x0078, 0x0080, 0x0068]` with `InvalidClockReading`.
- **Pageable versus pinned PCIe ceiling.** Pageable device-to-host transfers trailed pinned transfers across every buffer size from `4 KiB` (`0.26` versus `1.02 GB/s`) to `64 MiB` (`5.58` versus `6.59 GB/s`).
- **Unchecked.** Measurements cover one Cezanne + Ampere laptop topology on alternating-current power under thermal-performance fan policy (peak temperatures `50 C` GPU, `68 C` CPU). Battery P-state capping, PCIe Active State Power Management (`pcie_aspm=powersave`), and multi-socket Non-Uniform Memory Access (NUMA) links were not exercised.

## Decision

Linux `7.4.0-rc6` with `nvidia-open 620.85.02` is validated as the baseline platform for `E1` through `E3`. Multi-megabyte weight streaming (`>= 256 KiB` chunks) needs no artificial CPU keepawake spinner or `ryzenadj` override to reach full PCIe or NVMe speed, whereas latency-sensitive sub-`64 KiB` control transfers pay a `2x` fabric-wakeup tax if issued from deep idle. Downstream Cezanne SMU telemetry callers must pass byte offsets `[0x0664, 0x0668, 0x066C, 0x067C]` to `nomos_core::dataplane::decode_smu_pm_clocks`.
