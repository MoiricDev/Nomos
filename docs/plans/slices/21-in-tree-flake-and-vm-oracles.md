# Slice 21: In-Tree Flake and VM Oracles

- **Status.** In progress
- **Bookmark.** `stack/v0.2.1/21-in-tree-flake-and-vm-oracles`
- **Issue.** #21

## Goal

Provide a hermetic, single-input Nix flake that builds the Nomos Rust workspace binaries using official `rustc 1.100.1` and `cargo 1.100.1` tarballs without external Rust overlays, consolidates the NixOS modules on `fd4e:6f6d:6f73::/48`, and defines deterministic QEMU VM tests for two-node mesh bring-up and deadman generation rollback.

`nix flake check --no-build path:.` and `nix eval` succeed for all exported packages and VM test derivations, and the NixOS modules default to `fd4e:6f6d:6f73::1/48`, `http://[::1]:7441`, unprivileged `nomos-cell` execution, and direct `<prev>/bin/switch-to-configuration switch` rollback.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | — | Untouched |
| Port | — | Untouched |
| App | — | Untouched |
| Adapter | — | Untouched |
| Bin | — | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Workspace dependency lockfile | `Cargo.lock` | Hermetic crate vendoring via `pkgs.rustPlatform.importCargoLock` |
| Kernel WireGuard ULA mesh module | `nix/modules/mesh.nix` | Updated default ULA address and exercised by `nix/tests/mesh-two-node.nix` |
| Deadman rollback guard module | `nix/modules/deadman-rollback.nix` | Direct generation rollback and exercised by `nix/tests/generation-rollback.nix` |
| Cell systemd service module | `nix/modules/nomos-cell.nix` | Added `mode` option gating `DynamicUser` and `ProtectSystem=strict` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| In-tree Rust toolchain and package builder | `nix/lib/build-nomos.nix` | External `crane` or `rust-overlay` flake inputs in `flake.nix` |
| Two-node WireGuard mesh VM oracle | `nix/tests/mesh-two-node.nix` | Ad-hoc shell scripts outside `nix/tests/` |
| Deadman generation rollback VM oracle | `nix/tests/generation-rollback.nix` | Calls to `nixos-rebuild switch --rollback` inside `nix/modules/deadman-rollback.nix` |

## Oracle

- `nix flake check --no-build path:.` evaluates all `nixosModules`, `packages.x86_64-linux`, `checks.x86_64-linux`, and `devShells` against pinned `nixpkgs` (`nixos-26.11`).
- `nix eval` verifies derivation names for `packages.x86_64-linux.nomos-ctl`, `checks.x86_64-linux.mesh-two-node`, and `checks.x86_64-linux.generation-rollback`.
- `nix/tests/mesh-two-node.nix` acts as the behavioral oracle for `wg-nomos` bring-up on `fd4e:6f6d:6f73::/48`, `nftables` default-drop rules, and cross-tunnel IPv6 ICMP reachability.
- `nix/tests/generation-rollback.nix` acts as the behavioral oracle for deadman arming and direct `<prev>/bin/switch-to-configuration switch` execution without `nixos-rebuild`.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `nix/lib/build-nomos.nix` | $O(C + S)$ in crate count $C$ and source size $S$ | $O(C + S)$ store artifacts | No | Build-time evaluation only; not a runtime hot path |
| `deadman-rollback.nix` profile scan | $O(G)$ in system generation count $G$ | $O(1)$ shell variables | No | One-shot failure path |

## ADRs and Trust-Boundary Commits

None. This slice modifies Nix packaging, NixOS modules, VM test definitions, and this slice plan without touching `crates/`, `docs/adr/`, or `verification/`.

## Deletes

- Removed legacy `wireguard-wg0` import from `nix/modules/default.nix` and `nixosModules.default` in `flake.nix` (1 line each).
- Removed `nixos-rebuild switch --rollback` invocation in `nix/modules/deadman-rollback.nix` (1 line).

## Depends On

- `rust-toolchain.toml` (`1.100.1`)
- `Cargo.lock`

## Unchecked

- Full `nix build` of `packages.x86_64-linux.*` and full QEMU execution of `checks.x86_64-linux.*` are not run in this slice check; `nix flake check --no-build path:.` and `nix eval` verify evaluation and derivation construction.
