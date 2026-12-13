# Synthetic Fleet Templates and Local Demo

Operator fleet manifests, real IPv6 endpoints, WireGuard public keys, LUKS identifiers, and workload repositories remain outside public `Nomos`.
Private fleets reference `Nomos` as a Nix flake input (`inputs.nomos.url = "github:kmosoti/Nomos"`) and store secret key material in `LocalAgeVault` (`0700`/`0600` BLAKE3-verified `age` ciphertexts, optionally mirrored to a private cloud bucket) or `/run/credentials/*`.

## Reference Files

- [hosts.example.toml](hosts.example.toml): Three-node synthetic hub-and-spoke topology (`hub-01`, `edge-node-01`, `gpu-01`) using RFC 3849 documentation IPv6 (`[2001:db8:100::1]:51820`), RFC 4193 ULA `fd4e:6f6d:6f73::/48`, zero-value placeholder public keys, and `cipher://example-vault/...` URIs.
- [nixos-hub.example.nix](nixos-hub.example.nix): NixOS 26.11 configuration template consuming `nomos.nixosModules.archetype-gce-hub` (`system.etc.overlay`, `services.userborn`, daemonless Nix, bounded `journald`, `wg-nomos`-scoped OpenSSH, and `nomos-loom`).
- [nixos-edge.example.nix](nixos-edge.example.nix): NixOS 26.11 edge-node template consuming `nomos.nixosModules.archetype-edge-gpu-cell` (`services.userborn`, `nomos-cell`, the `[::1]:7441` binary-cache proxy, and the optional `gpu-driver-lab` `SystemGeneration` specialisation).

## Evaluating the Synthetic NixOS Configurations

Evaluate the exported synthetic `demo-hub` and `demo-edge` configurations locally without private infrastructure data:

```sh
nix eval path:.#nixosConfigurations.demo-hub.config.system.build.toplevel.drvPath
nix eval path:.#nixosConfigurations.demo-edge.config.system.build.toplevel.drvPath
```

## Exercising `nomos-ctl` Locally

Run these offline commands inside the workspace to inspect the compiled profile table, mesh address derivation, and offload budget gate without contacting any cloud API:

```sh
cargo run -p nomos-ctl -- profiles --json
cargo run -p nomos-ctl -- mesh status
cargo run -p nomos-ctl -- mesh enroll \
  --node hub-01 \
  --site 1 \
  --role hub \
  --pubkey AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= \
  --endpoint "[2001:db8:100::1]:51820"
cargo run -p nomos-ctl -- budget --db /tmp/nomos-demo-ledger.sqlite
```

Replace every placeholder endpoint, public key, bucket name, and `cipher://` URI before deploying to a private fleet.
