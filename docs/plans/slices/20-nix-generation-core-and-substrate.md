# Slice 20: Nix Generation Core and Substrate

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/20-nix-generation-core-and-substrate`
- **Issue.** none

## Goal

Deliver `#![no_std]` Nix store path validation, deterministic `narinfo` fingerprint building and parsing, `GenerationMachine` with `ClockStamp` deadman rollback semantics, the single-operation `GenerationControl` port, the `nomos-app::nix` convergence driver, and native Linux and mock adapters without shell execution.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-core/src/nix/{mod.rs,store_path.rs,narinfo.rs,generation.rs}` | Add `StorePathBasename`, `NarInfoFingerprint`, `GenerationMachine`, and generation domain types |
| Port | `crates/ports/nomos-substrate/src/nix.rs` | Add `GenerationControl` trait and `GenerationError` without `serde` or `std::io` |
| App | `crates/app/nomos-app/src/nix.rs` | Add `converge_generation` and `reconcile_deadman` driver functions |
| Adapter | `crates/adapters/nomos-substrate-{linux,mock}/src/nix.rs` | Add `LinuxGenerationControl` and `MockGenerationControl` |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| `Machine` state-machine trait | `nomos-core::machine::Machine` | Implement deterministic transitions in `GenerationMachine` |
| Suspend- and reboot-aware `ClockStamp` | `nomos-core::time::ClockStamp` | Anchor deadman confirmation windows across suspend and reboot |
| Linux `CLOCK_BOOTTIME` and `boot_id_hash` | `nomos-substrate-linux::boot_clock` | Sample `ClockStamp` in `LinuxGenerationControl` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| `nix-store-path` | `crates/core/nomos-core/src/nix/store_path.rs` | Duplicate `StorePathBasename` or `parse_store_path` outside `nomos-core::nix::store_path` |
| `GenerationControl` port trait | `crates/ports/nomos-substrate/src/nix.rs` | Duplicate generation control traits or `serde` derives in `ports/` |

## Oracle

- `crates/core/nomos-core/tests/nix_generation_oracle.rs` (`Trust-Boundary: verifier`):
  - Nixbase32 alphabet acceptance and rejection (`e`, `o`, `t`, `u`, wrong length, bad name characters).
  - `NarInfoFingerprint` deterministic sorting, deduplication, and round-trip parsing.
  - `GenerationMachine` commit-before-switch ordering, confirmation before deadline, deadman rollback on suspend expiry, and deadman rollback on reboot.
- `crates/adapters/nomos-substrate-linux/tests/bootspec_oracle.rs` (`Trust-Boundary: verifier`):
  - Parsing synthetic `org.nixos.bootspec.v1` `boot.json` files with specialisations.
  - Atomic temporary-symlink and `rename` profile symlink swapping in a temporary directory.

## Complexity

Let $n$ be the byte length of a store path or `boot.json` input, $r$ be the number of references in a `NarInfoFingerprint`, and $s$ be the number of specialisations in a bootspec document.

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `StorePathBasename::new` | $O(n)$ | $O(n)$ | No | Single-pass byte validation and copy |
| `NarInfoFingerprint::new` | $O(r \log r + n)$ | $O(r + n)$ | No | Sort and deduplicate reference list |
| `GenerationMachine::step` | $O(1)$ | $O(1)$ | No | Bounded state transition |
| `GenerationControl::observe_generation` | One I/O pass + $O(n + s)$ | $O(n + s)$ | No | Port cost contract |
| `GenerationControl::swap_profile_link` | One symlink + rename | $O(n)$ | No | Port cost contract |
| `GenerationControl::exec_switch_to_configuration` | One process exec | $O(1)$ | No | Port cost contract |

## ADRs and Trust-Boundary Commits

- [ADR 0030](../../adr/0030-nix-generation-and-bootspec-rollback.md): Nix generation convergence and bootspec deadman rollback (`Trust-Boundary: specification`).
- `Trust-Boundary: verifier`: `crates/core/nomos-core/tests/nix_generation_oracle.rs` and `crates/adapters/nomos-substrate-linux/tests/bootspec_oracle.rs`.

## Deletes

- None.

## Depends On

- `nomos-core::machine::Machine` and `nomos-core::time::ClockStamp`.

## Unchecked

- Live NixOS host `switch-to-configuration` execution against a booted `/run/current-system` (covered in tests via `MockGenerationControl` and synthetic temporary-directory profiles).
