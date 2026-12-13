# ADR 0030: Nix Generation Convergence and Bootspec Deadman Rollback

- **Status.** Accepted
- **Date.** 2026-12-13

## Context

Nomos targets Linux hosts managed through NixOS system profiles alongside traditional imperative Linux hosts.
Managing a NixOS host requires validating store paths, verifying closure fingerprints, inspecting `org.nixos.bootspec.v1` metadata, updating profile symlinks atomically, and invoking `switch-to-configuration` directly without shelling out to `nixos-rebuild` or `/bin/sh`.
A failed or stalled configuration switch can leave a host unreachable over the control plane.
Nomos therefore requires a deterministic deadman confirmation window bound to `CLOCK_BOOTTIME` and the kernel boot identifier so that lid-closed suspends and unexpected reboots both trigger automatic rollback to the previous generation.

## Decision

### 1. Pure Nix Store Path and Narinfo Primitives in Core

`nomos-core::nix` owns `#![no_std]` Nix store path validation (`StorePathBasename`), deterministic `narinfo` fingerprint formatting (`NarInfoFingerprint`), and the generation state machine (`GenerationMachine`).
`StorePathBasename` enforces the 32-character Nixbase32 digest alphabet (`0123456789abcdfghijklmnpqrsvwxyz`, excluding `e`, `o`, `t`, and `u`) followed by `-<name>`, and formats canonical `/nix/store/<basename>` paths.
`NarInfoFingerprint` builds and parses `1;<store_path>;<nar_hash>;<nar_size>;<comma_sorted_refs>` strings with sorted, deduplicated references so closure fingerprints are deterministic across platforms.

### 2. Commit-Before-Switch and Deadman Rollback Semantics

`GenerationMachine` implements `nomos_core::machine::Machine` and enforces commit-before-switch ordering:

1. When observed state differs from the target `GenerationSpec`, the machine transitions to `AwaitingConfirmation` and emits `SwapProfileLink` before `ExecSwitchToConfiguration`.
2. The confirmation deadline is anchored to a `ClockStamp` (`boot_id_hash`, `boottime_ns`, and `wall_epoch_secs`).
3. If `ConfirmHealth` arrives with `healthy = true` before `deadline.is_expired_at(now)`, the machine settles in `Confirmed`.
4. If `deadline.is_expired_at(now)` holds (either because `CLOCK_BOOTTIME` elapsed during active runtime or lid-closed suspend, or because `boot_id_hash` changed across a reboot), or if `SwitchCompleted { succeeded: false }` arrives, the machine transitions to `RolledBack` and emits effects to restore the previous generation.

### 3. Single-Operation Port and Native Linux Adapter

`nomos-substrate::nix::GenerationControl` exposes three synchronous, `serde`-free operations using domain types from `nomos-core::nix`: `observe_generation`, `swap_profile_link`, and `exec_switch_to_configuration`.
`nomos-substrate-linux::nix::LinuxGenerationControl` reads `/run/booted-system`, `/run/current-system`, and `/nix/var/nix/profiles/system*` via `readlink`, parses `org.nixos.bootspec.v1` from `boot.json` with `serde_json`, swaps profile symlinks by creating a temporary symlink and calling `rename`, and executes `<toplevel>/bin/switch-to-configuration` directly via `std::process::Command` with zero shell invocation.
`nomos-substrate-mock::nix::MockGenerationControl` provides an in-memory deterministic backend for application and oracle tests.

## Consequences

- Nix store path parsing, `narinfo` fingerprinting, and deadman rollback logic remain pure, `#![no_std]`, and panic-free inside `nomos-core`.
- `nomos-substrate` stays free of `serde` and `std::io` types in its signatures.
- Lid-closed suspends and reboots during an unconfirmed switch deterministically trigger rollback through `ClockStamp` without relying on wall-clock heuristics alone.
