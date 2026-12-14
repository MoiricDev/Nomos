# Slice 25: Inference Dataplane Boundaries and Research Grounding

- **Status.** Verified on stack
- **Bookmark.** `stack/v0.3.0-alpha.1/25-inference-dataplane-and-research`
- **Issue.** none

## Goal

Enforce the split between operating system control-plane storage and zero-copy inference dataplane storage ([ADR 0034](../../adr/0034-inference-dataplane-and-storage-boundaries.md)) across pure domain assessment, NixOS host configuration, and an empirical research grounding plan. `nomos-core::dataplane` owns `#![no_std]`, panic-free validators for filesystem boundaries, File Extent Map (`FS_IOC_FIEMAP`) Logical Block Address (LBA) translation, 4096-byte Generalized Graphics Unified Format (GGUF) tensor alignment, and System Management Unit (SMU) Power Management (PM) clock frames. `nix/modules/inference-dataplane.nix` exposes secret-free host tuning and evaluation-time B-tree File System (Btrfs) rejection through `flake.nix` and `nix/archetypes/edge-gpu-cell.nix`, while `docs/research/2026-12-13-zero-copy-inference-dataplane/` specifies the experiments required before any future runtime adapter slice lands.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-core/src/dataplane/{mod,storage,gguf,smu}.rs` | Add `#![no_std]` `assess_dataplane_fs`, `translate_fiemap_extent`, `validate_gguf_v3_alignment`, and `decode_smu_pm_clocks` |
| Port | — | Untouched |
| App | — | Untouched |
| Adapter | — | Untouched |
| Bin | — | Untouched |
| Nix | `nix/modules/inference-dataplane.nix`, `nix/modules/default.nix`, `nix/archetypes/edge-gpu-cell.nix`, `flake.nix` | Export `nixosModules.inference-dataplane`, wire opt-in `enableInferenceDataplane` into `edge-gpu-cell`, and enable it on synthetic `demo-edge` |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Core `#![no_std]` purity contract | `crates/core/PURITY.toml`, `nomos-xtask::purity` | Enforces zero external dependencies, zero panics outside tests, and zero `unsafe` in `nomos-core::dataplane` |
| Consolidated Nomos NixOS module set | `nix/modules/default.nix` | Imports `inference-dataplane.nix` alongside existing mesh, cell, loom, and binary-cache modules |
| Edge and accelerator cell NixOS archetype | `nix/archetypes/edge-gpu-cell.nix` | Exposes opt-in `enableInferenceDataplane` toggle without embedding private fleet inventory |
| Frozen-Proof anti-gaming verification gates | `crates/bin/nomos-xtask` | Verifies `SM-DATAPLANE-001`, `SM-DATAPLANE-002`, `dataplane-alignment` fuzzing, test hygiene, and trust boundaries |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Inference dataplane storage, `FS_IOC_FIEMAP`, GGUF alignment, and SMU validators | `nomos-core::dataplane` | Redefining `assess_dataplane_fs`, `translate_fiemap_extent`, or `validate_gguf_v3_alignment` outside `nomos-core::dataplane` |
| Secret-free inference dataplane NixOS module | `nix/modules/inference-dataplane.nix` | Personal hostnames, private mesh keys, or hardware-specific `unsafe` Foreign Function Interface (FFI) probe crates inside public `Nomos` |
| Zero-copy inference dataplane research grounding plan | `docs/research/2026-12-13-zero-copy-inference-dataplane/` | Unmeasured hardware performance claims presented as established facts |

## Oracle

- Black-box integration suite `crates/core/nomos-core/tests/dataplane_oracle.rs` verifies the exhaustive filesystem truth table (including `Indeterminate` on `0` magic under invariant N13 and `Variance` for `nodatacow` Btrfs), partition-offset LBA translation, dirty `FS_IOC_FIEMAP` flag rejection, 4096-byte GGUF v3 layout rejection, and finite SMU clock decoding.
- Active semantic mutants `SM-DATAPLANE-001` (dropped partition start sector offset) and `SM-DATAPLANE-002` (`nodatacow` Btrfs misclassified as `Satisfied`) in `tests/semantic-mutants/corpus.toml` are caught by their named oracle tests.
- In-tree fuzz harness `dataplane-alignment` exercises boundary inputs under linear heap-allocation ceilings and mandatory cover milestones.
- NixOS evaluation checks (`nix flake check --no-build path:.` and full `demo-edge` derivation evaluation) verify module composition and evaluation-time rejection of Btrfs for `expectedFilesystemType` and `dataplaneMountPath`.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `assess_dataplane_fs` | $O(1)$ | $O(1)$ | No | Constant-time match over filesystem magic and role; exhaustive truth-table oracle |
| `translate_fiemap_extent` | $O(1)$ | $O(1)$ | Yes | Fixed checked arithmetic and bitmask test; `SM-DATAPLANE-001` and fuzz oracle |
| `validate_gguf_v3_alignment` | $O(T)$ in tensor count $T$ | $O(1)$ | Yes | Single linear pass over `tensor_offsets` with zero heap allocation; fuzz cover and allocation ceiling |
| `decode_smu_pm_clocks` | $O(1)$ | $O(1)$ | No | Four fixed 4-byte little-endian slices and range checks; oracle and fuzz tests |
| `nix/modules/inference-dataplane.nix` evaluation | $O(M \log M)$ in declared `fileSystems` count $M$ | $O(M)$ Nix list entries | No | Build-time NixOS evaluation only; not a runtime hot path |

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: specification` — [ADR 0034](../../adr/0034-inference-dataplane-and-storage-boundaries.md) and `docs/architecture/capabilities.toml` `inference-dataplane` capability entry.
- `Trust-Boundary: verifier` — `crates/core/nomos-core/tests/dataplane_oracle.rs`, `SM-DATAPLANE-001` and `SM-DATAPLANE-002` semantic mutants, and the `dataplane-alignment` fuzz target in `crates/bin/nomos-xtask/`.
- Implementation commit 1 (`crates/core/`) — `crates/core/nomos-core/src/dataplane/{mod,storage,gguf,smu}.rs`.
- Implementation commit 2 (`nix/`, `flake.nix`) — `nix/modules/inference-dataplane.nix`, `nix/modules/default.nix`, `nix/archetypes/edge-gpu-cell.nix`, and `flake.nix`.
- Neutral documentation commit (`examples/fleet/`, `docs/plans/slices/`, `docs/research/`) — Slice 25 card, slice index, synthetic edge fleet template, and the 2026-12-13 zero-copy inference dataplane research plan.

## Deletes

- None.

## Depends On

- [ADR 0028](../../adr/0028-estate-zone-and-hybrid-vault.md)
- [ADR 0032](../../adr/0032-nixos-26-11-appliance-archetypes.md)
- [ADR 0033](../../adr/0033-anti-gaming-verification-and-frozen-proof.md)
- [ADR 0034](../../adr/0034-inference-dataplane-and-storage-boundaries.md)
- [Slice 23](23-nixos-26-11-appliance-archetypes.md)
- [Slice 24](24-anti-gaming-and-frozen-proof.md)

## Unchecked

- Linux `7.4-rc7` Last-Level Cache (LLC) scheduler behavior relative to the `7.4.0-rc6` baseline measured in `results/e0` through `results/e3` remains unchecked until `7.4-rc7` enters the pinned NixOS testing channel.
- Full `nix build` of synthetic `nixosConfigurations.demo-edge` is not executed in this slice; `nix flake check --no-build path:.` and derivation evaluation verify module evaluation and assertion behavior, while hardware validation ran via the isolated private-estate configuration.
