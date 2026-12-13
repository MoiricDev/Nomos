# ADR 0034: Inference Dataplane and Storage Boundaries

- **Status.** Accepted
- **Date.** 2026-12-13
- **Related.** [ADR 0000](0000-foundations.md), [ADR 0016](0016-core-purity.md), [ADR 0028](0028-estate-zone-and-hybrid-vault.md), [ADR 0030](0030-nix-generation-and-bootspec-rollback.md), [ADR 0032](0032-nixos-26-11-appliance-archetypes.md), [ADR 0033](0033-anti-gaming-verification-and-frozen-proof.md)

## Context

Accelerator nodes hosting local inference engines combine two workloads with opposing kernel requirements.
The operating system control plane and Nix store require atomic generations, metadata integrity, and crash recovery.
By contrast, weight loading and Key-Value (KV) cache spill paths stream gigabytes of aligned blocks between Non-Volatile Memory Express (NVMe) storage, host memory, and Graphics Processing Unit (GPU) memory over Peripheral Component Interconnect Express (PCIe) links.

Default Copy-on-Write (CoW) filesystems such as the B-tree File System (Btrfs) undermine zero-copy NVMe dataplanes through three concrete mechanisms.
First, Btrfs checksums data blocks on end-I/O kernel worker threads even during unbuffered `O_DIRECT` reads, adding Central Processing Unit (CPU) overhead to every 4096-byte transfer.
Second, CoW allocates fresh physical extents on every overwrite, causing write amplification on KV-cache spill files and silently invalidating Logical Block Address (LBA) offsets resolved via the File Extent Map (`FS_IOC_FIEMAP`) interface.
Third, disabling CoW with `chattr +C` (`nodatacow`) turns off data checksums and transparent compression while still triggering a one-time CoW split (`cow-once`) if a subvolume snapshot shares extents.
Meanwhile, native GPU Direct Memory Access (DMA) storage paths such as GPUDirect Storage (`cuFile`) operate without POSIX bounce buffers only on Ext4 (`EXT4_SUPER_MAGIC`) and the Extensible File System (`XFS_SB_MAGIC`), not on Btrfs.

In addition, raw `O_DIRECT` + `io_uring` passthrough probes over character namespace devices (`/dev/ngXnY`) require translating partition-relative `fe_physical` byte offsets using the backing partition's starting sector offset (`part_start_sectors`), rejecting dirty or unstable extent flags, verifying 4096-byte Generalized Graphics Unified Format (GGUF) v3 tensor alignment, and separating hardware-specific `unsafe` Foreign Function Interface (FFI) benchmark probes from the `#![no_std]`, `#![forbid(unsafe_code)]` Nomos core.

## Decision

### 1. Separate OS Control-Plane Storage from Dataplane Storage

Nomos separates control-plane filesystems from zero-copy inference storage in both NixOS configuration and pure domain assessment:

- **Control plane.** Root (`/`) and `/nix/store` may use Ext4 or Btrfs with transparent compression, snapshots, and integrity scrubs.
- **Inference dataplane.** Weight files, KV-cache spill slabs, and `FS_IOC_FIEMAP` raw-namespace passthrough targets must reside on pre-allocated non-CoW extents on Ext4 or XFS (`noatime`, `nodiratime`, `allocsize=16m`), or on a dedicated raw NVMe namespace.
- **Fail-closed assessment.** Default CoW Btrfs (`BTRFS_SUPER_MAGIC`) is assessed as `Variance` for all dataplane roles. Even when `nodatacow` is reported, `BTRFS_SUPER_MAGIC` is assessed as `Variance` for KV-cache spill and `FIEMAP` raw-namespace passthrough because snapshots can relocate extents beneath cached LBAs. Unknown or unreadable filesystem magic (`0`) is assessed as `Indeterminate` rather than guessed compliant.

### 2. Own Pure Dataplane Validators in `nomos-core::dataplane`

`crates/core/nomos-core/src/dataplane` owns `#![no_std]`, panic-free, zero-dependency domain primitives for dataplane assessment and alignment checks:

- `assess_dataplane_fs(magic, has_nocow, role)`: pure Assessment truth table across `EXT4_SUPER_MAGIC`, `XFS_SB_MAGIC`, `BTRFS_SUPER_MAGIC`, memory-backed filesystems (`TMPFS_MAGIC`), unknown magic, and `0` (`Indeterminate`).
- `translate_fiemap_extent(part_start_sectors, sector_bytes, extent)`: translates partition-relative `fe_physical` offsets to absolute namespace LBAs using checked arithmetic, rejecting `FIEMAP_EXTENT_UNKNOWN`, `FIEMAP_EXTENT_DELALLOC`, `FIEMAP_EXTENT_ENCODED`, `FIEMAP_EXTENT_NOT_ALIGNED`, `FIEMAP_EXTENT_UNWRITTEN`, `FIEMAP_EXTENT_SHARED`, non-4096-aligned offsets or lengths, and zero lengths or sector sizes.
- `validate_gguf_v3_alignment(header, tensor_offsets)`: verifies the `GGUF` magic prefix, version 3, power-of-two alignment at least 4096 bytes, 4096-byte `data_offset`, and monotonic 4096-byte tensor offsets.
- `decode_smu_pm_clocks(frame)`: validates System Management Unit (SMU) Power Management (PM) table binary clock frames for finite, in-range (`50.0` to `4000.0` MHz) Fabric Clock (FCLK), Unified Memory Controller Clock (UCLK), Memory Clock (MCLK), and System-on-Chip Clock (SOCCLK) readings.

### 3. Publish Secret-Free `nix/modules/inference-dataplane.nix`

`flake.nix` exports `nixosModules.inference-dataplane` (`services.nomos.inferenceDataplane`) and wires an opt-in `enableInferenceDataplane` toggle into `nix/archetypes/edge-gpu-cell.nix`:

- Configures Direct Memory Access (DMA) kernel parameters (`iommu=pt`, `transparent_hugepage=madvise`), sysctl knobs (`vm.max_map_count`, `kernel.numa_balancing`), NVMe queue `udev` rules (`scheduler=none`, `add_random=0`, `read_ahead_kb=0`, and `/dev/ng*` group access), memory-compacted static 2 MiB hugepage reservation (`sync`, cache drop, `compact_memory`, and strict read-back verification), and a bounded execution slice (`LimitMEMLOCK=infinity`, `LimitRTPRIO=99`).
- Evaluates a NixOS configuration assertion that rejects `"btrfs"` as `expectedFilesystemType` at evaluation time.
- Contains zero personal hostnames, private keys, or hardware-specific `unsafe` probe crates; private fleet estates import the archetype and isolate hardware FFI probes in external estate repositories ([ADR 0028](0028-estate-zone-and-hybrid-vault.md), [ADR 0032](0032-nixos-26-11-appliance-archetypes.md)).

## Consequences

- `nomos-core` enforces dataplane filesystem, `FS_IOC_FIEMAP`, GGUF alignment, and SMU telemetry invariants without breaking `#![no_std]` purity or workspace `unsafe_code = "forbid"`.
- Downstream accelerator cells inherit repeatable NixOS dataplane defaults while keeping real device paths, mesh keys, and hardware benchmark probes isolated inside encrypted operator estates.
- Empirical hardware floor measurements recorded under `docs/research/` feed future adapter slices only after measurement receipts exist.
