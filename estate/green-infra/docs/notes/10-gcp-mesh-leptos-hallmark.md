# 10 — Live GCP `moiric` `wg0` Mesh, Canonical `FabricO11y` (`:17440`) & Hallmark × Leptos `0.8.23` Cockpit

- **Jujutsu Change ID:** `vvttovwt`
- **Entry Points:** [`scripts/bootstrap-gcp-mesh.sh`](../../scripts/bootstrap-gcp-mesh.sh), [`crates/cockpit-leptos/`](../../crates/cockpit-leptos/), [`crates/fabric-telemetry/src/query_client.rs`](../../crates/fabric-telemetry/src/query_client.rs), [`crates/node-ctrl/src/governor_svc.rs`](../../crates/node-ctrl/src/governor_svc.rs), [`crates/node-ctrl/src/web_head.rs`](../../crates/node-ctrl/src/web_head.rs), [`scripts/build-wasm-head.sh`](../../scripts/build-wasm-head.sh), [`scripts/install-local.sh`](../../scripts/install-local.sh)

## What We Built & Why

### 1. Zero-Public-SSH Pure-IPv6 WireGuard `wg0` Mesh (`scripts/bootstrap-gcp-mesh.sh`)
- **Zero-Secret Metadata Invariant:** Each VM (`node-ctrl`, `node-observability`, `node-vcs`) generates its own WireGuard private key on-node (`/etc/wireguard/wg0.key`, `0600`); `node-ctrl` publishes **only** its public key via GCE guest-attributes (`green-infra/wg-pub`), and an `EXIT`/`INT`/`TERM` trap scrubs `startup-script` metadata from all VMs.
- **Laptop-Only ProxyCommand Relay:** Internal ULA peers (`node-observability` `fd20:5fa:d190:0:0:3:0:0`, `node-vcs` `fd20:5fa:d190:0:0:2:0:0`) are reached through `node-ctrl` (`fd10:100::1`) via laptop `ProxyCommand` with isolated `known_hosts` files (`known_hosts_jump` vs `known_hosts_peers`) so the mesh SSH private key never touches `node-ctrl`.
- **GCE IPv6 Forwarding + Router Advertisements (`accept_ra=2`):** Enabling `net.ipv6.conf.all.forwarding=1` on Linux drops RA-learned default routes unless `accept_ra=2` is explicitly set on `all`, `default`, and the primary NIC (`ens4`). `bootstrap-gcp-mesh.sh` persists this via `/etc/sysctl.d/99-green-infra-wg0.conf` and verifies `ip -6 route show default` on every run.
- **Debian 12 Live Edge Cases Resolved Idempotently:**
  - **Host glibc (`2.43`) -> Debian 12 (`2.36`) Runtime Isolation:** Bundled the 5 minimal shared libraries (`ld-linux-x86-64.so.2`, `libc.so.6`, `libm.so.6`, `libgcc_s.so.1`, `libresolv.so.2`, `4.8 MiB`) under `/opt/green-infra/lib` (`0755 root:root`) and patched staged copies via `patchelf --set-interpreter --set-rpath` with atomic `.stage.$$` unpack + SHA-256 manifest skip on unchanged re-runs. *(Backlog follow-up from Opus 5.5 Medium review: cross-compile against glibc `<= 2.36` or static musl to remove bundled glibc.)*
  - **`systemd 252` `systemd-socket-proxyd` IPv6 Target Syntax:** Debian 12's `systemd-socket-proxyd` splits `HOST:PORT` on the last colon without stripping `[...]`, so bracketed `[::1]:17440` / `[fd10:100::4]:17440` failed `getaddrinfo()`. Switching to unbracketed `::1:17440` (ingress) and `fd10:100::4:17440` (egress) and stopping stale proxy instances on `daemon-reload` fixed forwarding across all nodes.
  - **Filesystem Safety & Directory Modes:** Guarded `mkfs.ext4` on the 30 GB observability and 20 GB VCS disks with both `blkid -p` and `lsblk -ndo PTTYPE`, ensured `/usr/local/bin` and `/etc/green-infra` remain `0755 root:root` under `umask 077`, and preserved local workstation `fabric-server.service` / `fabric-daemon.service` completely untouched.

### 2. Canonical `FabricO11y` Custody Cluster (`:17440` over `wg0`)
- `node-observability` (`fd10:100::4`) mounts `/dev/disk/by-id/google-observability-data` (`30G ext4 noatime`) at `/var/lib/fabrico11y`, runs loopback-only `fabric-server` (`[::1]:17440`) bridged over `wg0` via `fabrico11y-wg0-ingress.socket` (`[fd10:100::4]:17440`), and enrolls 3 disjoint credential grants (`node-observability`, `node-ctrl`, `node-vcs`) plus a read-only `reader` token.
- `node-ctrl` (`fd10:100::1`) and `node-vcs` (`fd10:100::2`) forward local `spindle` records through `fabrico11y-wg0-egress.socket` (`[::1]:17440` -> `fd10:100::4:17440`).
- `crates/fabric-telemetry/src/query_client.rs` (`FabricQueryClient`) invokes `fabric-query progress` with `FABRIC_CREDENTIAL_FILE` (explicitly removing `FABRIC_CREDENTIAL` from child env, redacting token bytes on error, and setting `kill_on_drop(true)`), surfacing live multi-origin `canonical_frontiers` on `node-ctrl`'s `/v1/telemetry` endpoint.

### 3. Hallmark UI × Leptos `0.8.23` (`tachys`) Cockpit (`crates/cockpit-leptos`)
- Replaced ad-hoc JS DOM templating with a pure-Rust Leptos `0.8.23` (`tachys`) application rendered server-side (`ssr` feature) inside `node-ctrl` (`GET /`) and hydrated client-side (`csr` feature, `wasm-bindgen 0.2.130` + `wasm-opt -Oz` -> **`847,096 B`** `/pkg/cockpit_leptos_bg.wasm`, retaining the `184,491 B` `/app.wasm` legacy fallback).
- Enforced Hallmark visual-floor discipline and `modern-web-guidance` principles via automated `crates/cockpit-leptos/tests/hallmark_sloplint.rs` (`3/3`) and `store_runtime.rs` (`3/3`): semantic CSS custom-property tokens (`tokens.css`, `layout.css`, `components.css`), warm paper surface hierarchy, accessible landmarks/focus/keyboard palette navigation, honest null-vs-zero telemetry rendering, and zero framework bloat.

### 4. Independent Cross-Model Architecture & Craft Reviews
- **Opus 5.5 Medium (`opus-arch`, Gate 2 `GO`):** Verified zero private keys in GCE metadata, split-`known_hosts` `ProxyCommand`, `wg syncconf` pubkey drift check, `blkid -p` + `PTTYPE` disk guards, `accept_ra=2`, file-only `FABRIC_CREDENTIAL_FILE` + `kill_on_drop`, and 3-origin advancing custody frontiers.
- **Sonnet 5.5 High (`sonnet-craft`, Gate 2 `GO`):** Audited Hallmark visual craft, semantic token consistency, Leptos `0.8.23` `tachys` SSR/CSR hydration parity, and `hallmark_sloplint` enforcement across the cockpit views.

## How to Inspect & Verify

```bash
# Dry-run & idempotent live convergence against GCP project moiric
./scripts/bootstrap-gcp-mesh.sh --dry-run
./scripts/bootstrap-gcp-mesh.sh --apply

# Rebuild embedded Leptos WASM cockpit + update pinned ~/.local/opt/green-infra/
./scripts/build-wasm-head.sh
./scripts/install-local.sh

# Full workspace verification gates
cargo clippy --workspace --all-targets --offline --target-dir target -- -D warnings
cargo test --workspace --offline --target-dir target
cargo test -p core --release --offline --target-dir target -- --nocapture

# Live GCP moiric smoke checks over wg0
ping -6 -c 2 fd10:100::1 && ping -6 -c 2 fd10:100::2 && ping -6 -c 2 fd10:100::4
curl -sf -g "http://[fd10:100::1]:8080/health" | jq .
curl -sf -g "http://[fd10:100::1]:8080/v1/telemetry" | jq '{online, canonical_online, canonical_endpoint, canonical_frontiers, canonical_error}'
curl -sf -g "http://[fd10:100::2]:8081/v1/stats" | jq .
```

## Reference Links
- [Leptos 0.8 & `tachys` Fine-Grained Reactive Architecture](https://book.leptos.dev/)
- [Modern Web Guidance (MDN Web Docs — Semantic HTML, CSS Custom Properties, CSP & Accessibility)](https://developer.mozilla.org/en-US/docs/Web)
- [systemd `systemd-socket-proxyd(8)` Manual](https://www.freedesktop.org/software/systemd/man/latest/systemd-socket-proxyd.html)
- [Linux IPv6 `accept_ra=2` Sysctl Documentation](https://www.kernel.org/doc/Documentation/networking/ip-sysctl.txt)
- [WireGuard Protocol & `wg-quick` / `wg syncconf`](https://www.wireguard.com/protocol/)
