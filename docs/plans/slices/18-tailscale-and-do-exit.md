# Slice S18: Kernel-WireGuard Mesh Hub, Legacy Offload Retirement, and Tailscale/DigitalOcean Exit

Executed on 2026-12-13.

## M0 Inventory (Tailscale and DigitalOcean)

- **Tailscale peers:** `fedora-blade`, `g15-01`, `digitalocean-01`, `digitalocean-02`, `fabric-blade` online; `desktop-moto25o` (52 d), `olo-g15` (35 d), and `the-ministry-of-magic` (3 d) offline.
- **DigitalOcean audit:** Both `digitalocean-01` (69 d uptime, 0.00 load, stock Ubuntu + `caddy` + `fail2ban` + `tailscaled`) and `digitalocean-02` (69 d uptime, 0.01 load, stock Ubuntu + `tailscaled`) run zero Nomos, Moiric, Violet, or BARB workloads and are safe to destroy in the DigitalOcean console.
- **GitHub `kmosoti/infra`:** Full 257-ref bundle verified in `/data/nomos-vault/archive/` and `gs://moiric-nomos-vault/archive/` (round-trip decrypt + `git bundle verify` passed); repository archived read-only on GitHub.

## Always Free Mesh Hub (`nomos-hub-01`)

Provisioned on Google Cloud Platform (GCP) project `moiric` in `us-central1-a` strictly within the Always Free tier (`$0.00/mo`):

- **Instance:** `e2-micro`, 30 GiB `pd-standard`, `debian-12`, `green-infra-ipv6-only` (`IPV6_ONLY`, zero external IPv4), tags `node-ctrl` and `green-infra-mesh` (reusing `fw-wg-ingress-ctrl` UDP `51820` `::/0`).
- **WireGuard interface (`wg-nomos`):** Active via `wg-quick@wg-nomos` on `fd59:b69b:eb21::1/48`, MTU `1380`, external IPv6 endpoint `[2600:1900:4000:1b54:0:5::]:51820`, public key `Q4+nG3/okrhhKB36ZkWoVhFNqQ2K1IcL2bGGHlaSJ1g=`.
- **Admitted spokes:** `fedora-blade` (`fd59:b69b:eb21::2/48`, key `wg-fedora-blade.key.age`) and `g15-01` (`fd59:b69b:eb21::3/48`, key `wg-g15-01.key.age`), both `age`-encrypted in `/data/nomos-vault/keys/` and mirrored to `gs://moiric-nomos-vault/keys/`.

## Offload Binary Retirement

- Built and installed release `nomos-ctl` to `~/.local/bin/nomos-ctl`.
- Retired `~/.local/bin/offload-port` to `/data/nomos-vault/archive/offload-port.legacy-retired`.
- Updated the `cloud-offload-ops` skill to invoke `nomos-ctl budget` and `nomos-ctl profiles --json` with `c3d-standard-16-lssd`.

## Remaining Host-Privilege and Token-Gated Steps

1. **Permanent `kmosoti/infra` deletion:** `gh auth refresh -h github.com -s delete_repo && gh repo delete kmosoti/infra --yes` (keyring token lacks `delete_repo` scope).
2. **DigitalOcean droplet deletion:** Destroy `digitalocean-01` and `digitalocean-02` in the DigitalOcean control panel (no `doctl` API token is present locally).
3. **Dual-run spoke activation:** Stage `wg-nomos` on `fedora-blade` (`nmcli` / `wg-quick`, requires `sudo`) and `g15-01` (`nixosModules.nomos-mesh` via `g15-01-wired`), soak alongside `tailscale0`, then disable `tailscaled`.
4. **Release promotion:** Open `develop` to `main` pull request for `@kmosoti` CODEOWNER approval and cut the signed release tag.
