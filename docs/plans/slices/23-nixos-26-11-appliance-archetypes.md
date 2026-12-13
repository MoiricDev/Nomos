# Slice 23: NixOS 26.11 Appliance Archetypes

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/23-nixos-26-11-appliance-archetypes`
- **Issue.** none

## Goal

Provide reusable, secret-free NixOS 26.11 appliance archetype modules (`gce-hub` and `edge-gpu-cell`) under `nix/archetypes/` that compose `nix/modules/default.nix` with NixOS 26.11 defaults (`system.etc.overlay`, `services.userborn`, daemonless Nix on headless hubs, bounded `services.journald.settings.Journal`, `wg-nomos`-scoped OpenSSH, `[::1]:7441` local binary-cache proxying, and optional `specialisation.gpu-driver-lab`), while keeping real fleet inventories strictly in external private repositories.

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
| Consolidated Nomos NixOS module set | `nix/modules/default.nix` | Imported by both `gce-hub.nix` and `edge-gpu-cell.nix` |
| Kernel WireGuard ULA mesh module | `nix/modules/mesh.nix` | Provides `wg-nomos` on `fd4e:6f6d:6f73::/48` and scopes allowed TCP/UDP ports |
| Headless Loom service module | `nix/modules/nomos-loom.nix` | Bound to `[ulaAddress]:7440` and `[ulaAddress]:7443` by `gce-hub.nix` |
| Node-resident Cell service module | `nix/modules/nomos-cell.nix` | Toggled between `unprivileged` and `system-switch` by `edge-gpu-cell.nix` |
| Binary cache substituter module | `nix/modules/binary-cache.nix` | Pointed solely to `http://[::1]:7441` with zero static S3 HMAC files |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Headless GCE control-hub NixOS 26.11 archetype | `nix/archetypes/gce-hub.nix` | Hardcoded personal hostnames, live IPv6 endpoints, or `nix-daemon` enabled by default on hubs |
| Edge and accelerator cell NixOS 26.11 archetype | `nix/archetypes/edge-gpu-cell.nix` | Static S3 `netrc` credentials or non-loopback substituter defaults |
| Synthetic reference NixOS configurations | `flake.nix` (`nixosConfigurations.{demo-hub,demo-edge}`) | Private fleet inventories inside public `Nomos` |

## Oracle

- `nix flake check --no-build path:.` evaluates all `nixosModules`, `nixosConfigurations`, `packages.x86_64-linux`, `checks.x86_64-linux`, and `devShells` against pinned `nixpkgs` (`nixos-26.11`).
- `nix eval path:.#nixosConfigurations.demo-hub.config.system.build.toplevel.drvPath` and `nix eval path:.#nixosConfigurations.demo-edge.config.system.build.toplevel.drvPath` evaluate full NixOS system derivations cleanly without private infrastructure data.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `nix/archetypes/gce-hub.nix` evaluation | $O(M + P)$ in module options $M$ and peers $P$ | $O(M + P)$ Nix attrsets | No | Build-time evaluation only; not a runtime hot path |
| `nix/archetypes/edge-gpu-cell.nix` evaluation | $O(M + K)$ in module options $M$ and keys $K$ | $O(M + K)$ Nix attrsets | No | Build-time evaluation only; not a runtime hot path |

## ADRs and Trust-Boundary Commits

- Commit 1 (`Trust-Boundary: specification`): adds [ADR 0032](../../adr/0032-nixos-26-11-appliance-archetypes.md) and indexes ADRs 0031 and 0032 in [docs/adr/README.md](../../adr/README.md).
- Commit 2 (neutral paths): adds `nix/archetypes/`, updates `flake.nix`, `examples/fleet/`, and `docs/plans/slices/`.

## Deletes

- None.

## Depends On

- [ADR 0028](../../adr/0028-estate-zone-and-hybrid-vault.md)
- [ADR 0032](../../adr/0032-nixos-26-11-appliance-archetypes.md)
- [Slice 21](21-in-tree-flake-and-vm-oracles.md)

## Unchecked

- Full `nix build` of `nixosConfigurations.demo-hub` and `nixosConfigurations.demo-edge` is not run in this slice check; `nix flake check --no-build path:.` and `nix eval` verify full NixOS module evaluation and derivation construction.
