# ADR 0032: Reusable NixOS 26.11 Appliance Archetypes and External Fleet Separation

- **Status.** Accepted
- **Date.** 2026-12-13
- **Related.** [ADR 0020](0020-reusable-nixos-modules.md), [ADR 0028](0028-estate-zone-and-hybrid-vault.md), [ADR 0029](0029-kernel-wireguard-ipv6-mesh.md), [ADR 0030](0030-nix-generation-and-bootspec-rollback.md)

## Context

[ADR 0020](0020-reusable-nixos-modules.md) established individual `services.nomos.*` modules under `nix/modules/`, and [ADR 0028](0028-estate-zone-and-hybrid-vault.md) separated private fleet inventories from the public `Nomos` repository.
Operating headless cloud control hubs and edge accelerator nodes on NixOS 26.11 still required each private fleet flake to reassemble the same base system defaults, systemd-journald bounds, SSH binding rules, and local binary-cache proxy wiring.
Duplicating those defaults across downstream fleets risks drift in security posture, unbounded log growth on small root disks, and accidental exposure of daemon or SSH sockets outside the `wg-nomos` Unique Local Address (ULA) mesh.

NixOS 26.11 also provides an immutable appliance stack well suited to converged nodes.
It combines `system.etc.overlay` for overlay-mounted `/etc`, `services.userborn` for declarative user and group provisioning without Perl activation scripts, daemonless Nix (`nix.daemon.enable = false`) on headless hubs that receive pre-built closures, and `specialisation` profiles for switching accelerator driver stacks as a `SystemGeneration`.

## Decision

### 1. Publish Two Secret-Free Archetype Modules Under `nix/archetypes/`

`flake.nix` exports two composable NixOS 26.11 archetype modules that import `nix/modules/default.nix` and expose typed `options.services.nomos.archetypes.*` interfaces with `lib.mkDefault` baselines:

- **`nix/archetypes/gce-hub.nix` (`nixosModules.archetype-gce-hub`).** Defines `options.services.nomos.archetypes.gceHub` for headless cloud control hubs. It sets `system.stateVersion = lib.mkDefault "26.11"`, `system.etc.overlay.enable = lib.mkDefault true`, `services.userborn.enable = lib.mkDefault true`, `nix.daemon.enable = lib.mkDefault false`, and `services.journald.settings.Journal.SystemMaxUse = lib.mkDefault "256M"`. It configures `services.openssh` to listen only on the configured `wg-nomos` ULA address with root login and password authentication disabled, and wires `services.nomos.mesh` and `services.nomos.loom`.
- **`nix/archetypes/edge-gpu-cell.nix` (`nixosModules.archetype-edge-gpu-cell`).** Defines `options.services.nomos.archetypes.edgeGpuCell` for edge and accelerator nodes. It sets `system.stateVersion = lib.mkDefault "26.11"`, `services.userborn.enable = lib.mkDefault true`, and bounded `services.journald.settings.Journal` storage. It configures `services.nomos.cell` with an optional `mode = "system-switch"` toggle, points `services.nomos.binaryCache` solely to the host-local leased substituter proxy at `http://[::1]:7441` with zero static S3 Hash-based Message Authentication Code (HMAC) files, and exposes an optional `enableDriverLabSpecialisation` boolean that generates `specialisation.gpu-driver-lab` as a selectable `SystemGeneration`.

### 2. Enforce External Fleet Separation and Synthetic Reference Configurations

Both archetype modules contain zero personal hostnames, real IPv6 addresses, cloud project identifiers, bucket names, or live WireGuard public keys.
Private operator fleets import `nomos.nixosModules.archetype-gce-hub` or `nomos.nixosModules.archetype-edge-gpu-cell` from an external repository and supply real keys, peer endpoints, and hardware file systems there.
Public `Nomos` exports synthetic `nixosConfigurations.demo-hub` and `nixosConfigurations.demo-edge` (and matching templates in `examples/fleet/`) using RFC 3849 `2001:db8::/32` outer endpoints, `fd4e:6f6d:6f73::/48` ULA defaults, and synthetic placeholder keys so `nix flake check --no-build` and `nix eval` verify full NixOS evaluation without private infrastructure data.

## Consequences

- Downstream private fleets inherit NixOS 26.11 appliance defaults (`system.etc.overlay`, `services.userborn`, bounded `journald`, `wg-nomos`-scoped OpenSSH, and `[::1]:7441` cache proxying) through two versioned flake modules while retaining `lib.mkDefault` override flexibility.
- Headless control hubs avoid running `nix-daemon` when receiving pre-built closures, reducing attack surface and background memory use.
- Accelerator nodes can test alternate driver stacks via `specialisation.gpu-driver-lab` while keeping deadman rollback and `SystemGeneration` switching uniform.
