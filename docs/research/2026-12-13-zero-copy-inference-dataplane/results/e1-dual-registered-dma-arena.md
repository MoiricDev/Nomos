# Result: E1 Dual-Registered DMA Arena Matrix

- **Experiment.** `E1`, [grounding-plan.md](../grounding-plan.md#e1-dual-registered-dma-arena-matrix), [Slice 25](../../../plans/slices/25-inference-dataplane-and-research.md).
- **Question.** Which `128 MiB` fixed-slab Direct Memory Access (DMA) arena modes (`A1a` through `A4`) succeed under simultaneous `io_uring::Submitter::register_buffers` and Compute Unified Device Architecture (CUDA) `cuMemHostRegister_v2` page pinning across both registration orders (`uring_first` and `cuda_first`), with zero steady-state heap allocations?
- **Outcome.** Rival pinning-conflict hypothesis falsified on Linux `7.4.0-rc6` + `nvidia-open 620.85.02` (`iommu=pt`). All `10` `(mode, order)` combinations (`5` modes across `2` registration orders) succeeded with `alloc_rc = Ok(())`, `uring_rc = Ok(())`, `cuda_rc = Ok(())`, zero kernel or driver errors, clean unregistration on `Drop`, and `0` steady-state global heap allocations across `64` slot acquire-and-release cycles. `A1a` (`MAP_HUGETLB | MAP_POPULATE` with `CU_MEMHOSTREGISTER_PORTABLE`, `uring_first`) was selected as the primary Stage 2 arena, with `A2` (`MADV_HUGEPAGE` + `mlock` + `PORTABLE`) confirmed as a zero-boot-reservation equivalent when static `nr_hugepages = 0`.

## Context

| Field | Value |
| --- | --- |
| Kernel and driver | Linux `7.4.0-rc6`, `iommu=pt`, `transparent_hugepage=madvise`, NVIDIA Open Kernel Module `620.85.02` (CUDA `13.5` / `13050`, Ampere `sm_86`) |
| Hugepage setup | `sync`, `/proc/sys/vm/drop_caches = 3`, `/proc/sys/vm/compact_memory = 1`, `128` static `2 MiB` hugepages (`256 MiB`) reserved on `node0` with strict read-back check (`actual == 128`), reset to `0` immediately after Stage 1 |
| Arena geometry | `128 MiB` (`134,217,728` bytes) divided into `32` fixed `4 MiB` (`4,194,304`-byte) chunks managed by lock-free atomic bitset `SlabDmaArena` implementing stable Rust `1.100.1` `std::alloc::Allocator` |
| Allocator oracle | `CountingSystemAlloc` installed as `#[global_allocator]` in `g15-experimental` |
| Estate receipts | `runs/stage1_arenas.jsonl`, `runs/phase_c_meta.log` |

## Registration Matrix Results

Each cell below ran `Stage1Arena::probe` for `134,217,728` bytes (`32 x 4 MiB`), recorded independent return codes from `mmap`/`mlock`/`cuMemHostAlloc`, `io_uring::Submitter::register_buffers` (`1` contiguous `iovec`), and `cuMemHostRegister_v2`, exercised `64` steady-state slab slot acquisitions under `CountingSystemAlloc`, and verified clean `Drop` release:

| Mode | Backing and Flags | Order | `alloc_rc` / `mlock_rc` | `uring_rc` | `cuda_rc` | `HugePages_Free` (Before -> After Drop) | Steady-State `global_allocs` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `A1a` | `MAP_HUGETLB \| MAP_POPULATE` + `PORTABLE` (`0x01`) | `uring_first` | `Ok` / `n/a` | `Ok` | `Ok` | `128 -> 128` (`64` used live) | `0` (`0 B`) |
| `A1a` | `MAP_HUGETLB \| MAP_POPULATE` + `PORTABLE` (`0x01`) | `cuda_first` | `Ok` / `n/a` | `Ok` | `Ok` | `128 -> 128` (`64` used live) | `0` (`0 B`) |
| `A1b` | `MAP_HUGETLB \| MAP_POPULATE` + `PORTABLE \| DEVICEMAP` (`0x03`) | `uring_first` | `Ok` / `n/a` | `Ok` | `Ok` | `128 -> 128` (`64` used live) | `0` (`0 B`) |
| `A1b` | `MAP_HUGETLB \| MAP_POPULATE` + `PORTABLE \| DEVICEMAP` (`0x03`) | `cuda_first` | `Ok` / `n/a` | `Ok` | `Ok` | `128 -> 128` (`64` used live) | `0` (`0 B`) |
| `A2` | `MAP_ANONYMOUS` + `MADV_HUGEPAGE` + `mlock` + `PORTABLE` | `uring_first` | `Ok` / `Ok` | `Ok` | `Ok` | `128 -> 128` (`0` static used) | `0` (`0 B`) |
| `A2` | `MAP_ANONYMOUS` + `MADV_HUGEPAGE` + `mlock` + `PORTABLE` | `cuda_first` | `Ok` / `Ok` | `Ok` | `Ok` | `128 -> 128` (`0` static used) | `0` (`0 B`) |
| `A3` | `cuMemHostAlloc(PORTABLE)` (`0x01`) | `uring_first` | `Ok` / `n/a` | `Ok` | `Ok` | `128 -> 128` (`0` static used) | `0` (`0 B`) |
| `A3` | `cuMemHostAlloc(PORTABLE)` (`0x01`) | `cuda_first` | `Ok` / `n/a` | `Ok` | `Ok` | `128 -> 128` (`0` static used) | `0` (`0 B`) |
| `A4` | Pageable heap `Vec<u8>` (`cuda_attempted = false`) | `uring_first` | `Ok` / `n/a` | `Ok` | `Ok` (not registered) | `128 -> 128` (`0` static used) | `0` (`0 B`) |
| `A4` | Pageable heap `Vec<u8>` (`cuda_attempted = false`) | `cuda_first` | `Ok` / `n/a` | `Ok` | `Ok` (not registered) | `128 -> 128` (`0` static used) | `0` (`0 B`) |

Zero `pswpin`, zero `pswpout`, and zero `pgmajfault` increments occurred across the entire `10`-mode sweep (`pgmajfault` remained constant at `6635`).

## Mechanisms Behind the `10/10` Compatibility

Three kernel and driver mechanisms explain why earlier Linux `5.x` / proprietary-driver dual-pinning failures did not trigger here:

1. **Coexisting `FOLL_LONGTERM` user-page pins on `hugetlb` and Transparent Huge Pages (THP).** Both `io_uring::register_buffers` (`io_sqe_buffer_register` -> `pin_user_pages_fast(FOLL_WRITE | FOLL_LONGTERM)`) and `nvidia-open 620.85.02` (`os_lock_user_pages` -> `pin_user_pages`) increment the compound folio pin refcount (`GUP_PIN_COUNTING_BIAS`) without mutating Virtual Memory Area (VMA) ownership flags that would block a second long-term pin. Registration order (`uring_first` versus `cuda_first`) is therefore commutative for `A1a`, `A1b`, and `A2`.
2. **Single-`iovec` size under the `1 GiB` kernel `io_uring` buffer cap.** Registering the `128 MiB` arena as one contiguous `iovec` keeps `iov_len` well below Linux `io_uring`'s `SZ_1G` (`1 GiB`) per-buffer limit while allowing `ReadFixed` and `UringCmd80` (`IORING_URING_CMD_FIXED`) to address arbitrary `4 KiB`-aligned chunk offsets inside buffer index `0`.
3. **Anonymous user-mapped `cuMemHostAlloc` VMAs in `A3`.** Under `nvidia-open 620.85.02` with `iommu=pt`, `cuMemHostAlloc(CU_MEMHOSTALLOC_PORTABLE)` maps normal anonymous RAM pages rather than `VM_IO | VM_PFNMAP` device-bar memory, allowing `io_uring` `pin_user_pages` to pin the region (`uring_rc = Ok(())`). Relying on `A3` remains fragile across driver branches or non-passthrough IOMMU configurations because the CUDA driver owns the VMA creation flags.

## Zero-Allocation Slab Proof and Negative Controls

- **Steady-state allocation gate.** In both live `g15-experimental stage1` receipts (`64` slot acquisitions per mode) and the offline integration test `steady_state_slab_dma_arena_has_zero_global_allocs` (`64` rounds of `Vec::with_capacity_in(4096, &arena)`, in-place `Vec::try_reserve(4096)` growth, and `try_acquire_slot()`), `CountingSystemAlloc` recorded `alloc_count == 0` and `dealloc_count == 0`.
- **Non-panicking capacity exhaustion (negative control).** Requesting `Vec::try_reserve(32_768)` inside a `16,384`-byte chunk returns `Err(TryReserveError)` cleanly without touching the global heap or panicking, and exhausting all `num_chunks` bits in `free_bitmap` causes `try_acquire_slot()` to return `None`.
- **Drop ordering invariant.** `Stage1Arena::drop` explicitly unregisters and drops its `IoUring` file descriptor before `Stage1BackingCleanup` invokes `cuMemHostUnregister`, `munlock`, and `munmap`, preventing stale kernel Direct Memory Access page pins after VMA teardown.

## Unchecked Boundaries

- Arena sizes above `1 GiB` (which require splitting `register_buffers` across multiple `iovec` entries to stay within Linux `io_uring`'s `1 GiB` per-`iovec` ceiling) were not exercised because `128 MiB` to `256 MiB` exceeds the `2`-stream to `32`-slot ping-pong working set on `7.1 GiB` edge nodes.
- Strict Input-Output Memory Management Unit translation mode (`iommu=force` without `iommu=pt`) and proprietary closed-source `nvidia.ko` builds were not tested.

## Decision

1. **Primary high-throughput arena (`A1a`).** When an operator enables compacted static hugepages (`services.nomos.inferenceDataplane.hugepages2MiB > 0`), `A1a` (`MAP_HUGETLB | MAP_POPULATE` + `io_uring::register_buffers` + `cuMemHostRegister(PORTABLE)`, `uring_first`) provides `2 MiB` page-table entries (`512x` fewer Translation Lookaside Buffer (TLB) and IOMMU entries than `4 KiB` pages) without `DEVICEMAP` GPU virtual-address bar consumption (`A1b`). `A1a` (`uring_first`) is selected for `E2`.
2. **Default zero-reservation fallback (`A2`).** Because `nix/modules/inference-dataplane.nix` defaults `hugepages2MiB = 0` so idle host RAM is never stranded at boot ([ADR 0034](../../../adr/0034-inference-dataplane-and-storage-boundaries.md)), `A2` (`MAP_ANONYMOUS` + `MADV_HUGEPAGE` + `mlock` + dual registration) is validated as the drop-in runtime arena whenever static hugepages are unreserved.
