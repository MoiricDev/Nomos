# 08 — Declarative NixOS Flake, WireGuard IPv6 (`wg0`) & Dead-Man Rollback (`nix/`)

- **Jujutsu Change ID:** `qpooyusy`
- **Entry Point:** [`flake.nix`](../../flake.nix), [`flake.lock`](../../flake.lock), [`nix/`](../../nix/)

## What We Built & Why

All three persistent GCP VMs (`node-ctrl`, `node-vcs`, `node-agent-harness`) are defined declaratively in NixOS (`nixos-24.11`) with zero-trust secret boundaries enforced at Nix evaluation time:

- **`nix/modules/base-ipv6.nix`:** Pure-IPv6 GCP guest networking (`DHCP = "ipv6"`, `IPv6AcceptRA = true`, `nftables`), SSH bound strictly inside `wg0` (`interfaces.wg0.allowedTCPPorts = [ 22 ]`), and bounded `journald` memory for `e2-micro` guests.
- **`nix/modules/wireguard-wg0.nix`:** Shared `wg0` IPv6 overlay module (`MTUBytes = "1360"`, `PersistentKeepalive = 25`, private key read via `systemd` `LoadCredential`, UDP `51820` opened ONLY when `listenPort != null` on `node-ctrl`).
- **`nix/modules/secrets.nix`:** Compile-time NixOS `assertions` enforcing:
  - Upstream LLM credentials ONLY on `node-ctrl` (`LoadCredentialEncrypted = [ "llm-api-key:..." ]`).
  - Google Drive `drive.file` credentials ONLY on `node-vcs`.
  - **ZERO** LLM or Drive credentials on `node-agent-harness`.
- **`nix/modules/deadman-rollback.nix`:** 90-second `systemd` dead-man switch timer that probes `http://[fd10:100::1]:8080/health` and automatically executes `nixos-rebuild switch --rollback` if health confirmation fails.
- **`nix/nodes/{ctrl,vcs,agent-harness}.nix`:** Hardened systemd units (`DynamicUser`, `ProtectSystem = "strict"`, `PrivateTmp`, `MemoryMax`) plus `pkgs.bubblewrap` on `node-agent-harness`.

## How to Inspect & Verify

```bash
nix --extra-experimental-features 'nix-command flakes' eval --json path:.#clusterMeta
nix --extra-experimental-features 'nix-command flakes' eval --json path:.#nixosConfigurations.node-ctrl.config.networking.hostName
nix --extra-experimental-features 'nix-command flakes' eval --json path:.#nixosConfigurations.node-agent-harness.config.assertions --apply 'xs: builtins.all (a: a.assertion) xs'
```
