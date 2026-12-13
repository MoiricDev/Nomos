# `green-infra` — Durable Development Plan & Learning Ledger

> **Architecture Goal:** Ephemeral laptop control cockpit (`node-cockpit`) + 100% Pure-IPv6 GCP cluster (`us-central1-a`, ~\$36.17/mo across 26 active resources) + 20 TB Google Drive packed content-addressed storage (\$0/mo GCP storage).

This document is tracked in Jujutsu (`jj`) alongside the code. Every milestone records its **stable `jj` Change ID**, code entry points, verification gate, and a dedicated learning note in [`docs/notes/`](./notes/) with curated documentation links.

> **Core Design Invariant — Strict Sans-I/O:** Every protocol, planner, rate limiter, bundle packer, and agent FSM lives in a **pure, synchronous, zero-I/O core** (`no tokio`, `no reqwest`, `no fs`, `no SystemTime::now`, `no env::var`). Time, randomness, network bytes, and DB reads enter as explicit inputs; side effects leave as explicit `Command`/`Action` values executed by a thin **imperative shell**. This unlocks Deterministic Simulation Testing (DST) across the entire cluster.

---

## Live Implementation Ledger

| Step | Node / Scope | Status | `jj` Change | Code & Config | Learning Note |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **0A** | Workspace bootstrap (`jj`, Rust `1.100.0`, `petgraph`) | Done | `txxpuxyw` | [`Cargo.toml`](../Cargo.toml), [`rust-toolchain.toml`](../rust-toolchain.toml) | [`00-bootstrap.md`](./notes/00-bootstrap.md) |
| **0B** | Durable plan & learning notes framework | Done | `vxmxloor` | [`docs/PLAN.md`](./PLAN.md) | [`00-bootstrap.md`](./notes/00-bootstrap.md) |
| **1A** | GCP ADC auth foundation (`google-cloud-auth`) + `auth-check` | Done | `yyqkvqzx` | [`crates/reconciler/src/auth.rs`](../crates/reconciler/src/auth.rs), [`crates/shell/src/gcp_auth.rs`](../crates/shell/src/gcp_auth.rs), [`src/main.rs`](../src/main.rs) | [`01-gcp-auth.md`](./notes/01-gcp-auth.md) |
| **1B** | Dedicated GCP project, IAM & short-lived SA impersonation | Done | `rnlpzoms` | [`crates/reconciler/src/auth.rs`](../crates/reconciler/src/auth.rs), [`crates/shell/src/gcp_auth.rs`](../crates/shell/src/gcp_auth.rs) | [`01b-iam-impersonation.md`](./notes/01b-iam-impersonation.md) |
| **1R** | Strict Sans-I/O `core/` + Tokio `shell/` refactor | Done | `tuvpxons` | [`crates/reconciler/`](../crates/reconciler/), [`crates/shell/`](../crates/shell/) | [`01-sans-io-architecture.md`](./notes/01-sans-io-architecture.md) |
| **1C** | Separate 20 TB Google Drive OAuth2 (`drive.file` PKCE FSM) | Done | `ovymvonm` | [`crates/drive-store/src/oauth.rs`](../crates/drive-store/src/oauth.rs) | [`06-drive-packed-store.md`](./notes/06-drive-packed-store.md) |
| **2** | 4-Tier `petgraph` Reconciler Core, Topology DAG, Group-Commit Shell & DST | Done | `mvvlkrsv` | [`crates/reconciler/`](../crates/reconciler/), [`crates/shell/src/runtime.rs`](../crates/shell/src/runtime.rs), [`crates/shell/src/wal.rs`](../crates/shell/src/wal.rs) | [`02-four-tier-reconciler-engine.md`](./notes/02-four-tier-reconciler-engine.md) |
| **2B** | Modular `boundary`/`reconciler`/`core`/`shell` zero-alloc dataplane | Done | `mkvvzmxo` | [`crates/boundary/`](../crates/boundary/), [`crates/core/`](../crates/core/), [`crates/shell/`](../crates/shell/) | [`03-modular-boundary-core-shell.md`](./notes/03-modular-boundary-core-shell.md) |
| **2C** | Pure Rust Local UI (`crates/infra-ui`, Iced 0.14 × Hallmark Floor Gates) | Done | `wypnszns` | [`crates/infra-ui/`](../crates/infra-ui/) | [`04-infra-ui.md`](./notes/04-infra-ui.md) |
| **3** | Pure-IPv6 GCP REST provider, drift evaluator & CLI `diff`/`apply` | Done | `zmlzzqpq` | [`crates/gcp-provider/`](../crates/gcp-provider/), [`src/main.rs`](../src/main.rs) | [`05-gcp-ipv6-provider.md`](./notes/05-gcp-ipv6-provider.md) |
| **4** | Declarative NixOS flake, WireGuard IPv6 (`wg0`), `LoadCredential=` & dead-man | Done | `qpooyusy` | [`flake.nix`](../flake.nix), [`nix/`](../nix/) | [`08-nixos-wireguard-secrets.md`](./notes/08-nixos-wireguard-secrets.md) |
| **5** | 20 TB Google Drive Zstd bundle packer, quota governor & SQLite `fileId` catalog | Done | `ovymvonm` | [`crates/drive-store/`](../crates/drive-store/) | [`06-drive-packed-store.md`](./notes/06-drive-packed-store.md) |
| **6** | `node-vcs`: Authoritative IPv6 VCS sync server + Drive packed store + CI webhook | Done | `rwyoxrkp` | [`crates/node-vcs/`](../crates/node-vcs/) | [`07-substrate-daemons.md`](./notes/07-substrate-daemons.md) |
| **7** | `node-ctrl`: Zero-trust LLM lease broker (`LoadCredential=`) + UI control API | Done | `rwyoxrkp` | [`crates/node-ctrl/`](../crates/node-ctrl/) | [`07-substrate-daemons.md`](./notes/07-substrate-daemons.md) |
| **8** | `node-ci-runner`: Cloud Batch Spot scale-to-0 superseding `ChangeId` dispatcher | Done | `rwyoxrkp` | [`crates/node-ctrl/src/ci.rs`](../crates/node-ctrl/src/ci.rs) | [`07-substrate-daemons.md`](./notes/07-substrate-daemons.md) |
| **9** | `node-agent-harness`: Sans-IO Rust FSM + `/usr/bin/bwrap` isolated sandbox | Done | `rwyoxrkp` | [`crates/agent-harness/`](../crates/agent-harness/) | [`07-substrate-daemons.md`](./notes/07-substrate-daemons.md) |
| **10** | Full IPv6 loopback substrate E2E (`node-ctrl` + `node-vcs` + `bwrap` + `infra-ui`) | Done | `zrwsxxtx` | [`tests/substrate_e2e.rs`](../tests/substrate_e2e.rs) | [`07-substrate-daemons.md`](./notes/07-substrate-daemons.md) |
| **11** | `crates/iso-diagram` Rust eDSL + 12 2.5D hardware sprites, Steam-inspired panels, `--simulate`, `--scene`, Warm Paper, Markdown & 3-Gate `iced_test`/`iced-mcp` | Done | `vvttovwt` | [`crates/iso-diagram/`](../crates/iso-diagram/), [`crates/infra-ui/`](../crates/infra-ui/), [`.mcp.json`](../.mcp.json) | [`04-infra-ui.md`](./notes/04-infra-ui.md) |
| **12** | **FabricO11y (`v0.1.0-alpha.2`) Telemetry Integration:** `crates/fabric-telemetry`, NixOS `greenInfra.observability` roles & live `infra-ui` Cockpit (`--fabric` / `live-host`) | Done | `vvttovwt` | [`crates/fabric-telemetry/`](../crates/fabric-telemetry/), [`nix/modules/fabrico11y.nix`](../nix/modules/fabrico11y.nix), [`crates/infra-ui/`](../crates/infra-ui/) | [`04-infra-ui.md`](./notes/04-infra-ui.md) |
| **13** | **Full `moiric` Deployment (`node-observability`) & Services Dashboard:** 28-node topology (`\$36.17/mo`), [`observability.nix`](../nix/nodes/observability.nix), `[fd10:100::4]:17440` live proof & Left-Pane Services Navigator | Done | `vvttovwt` | [`topology/mod.rs`](../crates/reconciler/src/topology/mod.rs), [`services.rs`](../crates/infra-ui/src/services.rs), [`view_dashboard.rs`](../crates/infra-ui/src/view_dashboard.rs) | [`04-infra-ui.md`](./notes/04-infra-ui.md) |
| **14** | **Tracks 1–4 Hardening, Perf & Cleanup:** NixOS JSON bootstrap + `systemd-socket-proxyd` `:17440` + locked `flake.lock`, `2.25x` 12-pkt crypto (`1.83` IPC) & `17.7x` `GRNB0002` unpack, `infra-ui` `sim-live` + `canvas::Cache` + `Drop` cleanup, Cloud Batch Spot spec (`ci.rs`), and `target/debug` `-82%` prune | Done | `vvttovwt` | [`nix/modules/fabrico11y.nix`](../nix/modules/fabrico11y.nix), [`flake.lock`](../flake.lock), [`crates/shell/src/crypto.rs`](../crates/shell/src/crypto.rs), [`crates/drive-store/src/bundler.rs`](../crates/drive-store/src/bundler.rs), [`crates/node-ctrl/src/ci.rs`](../crates/node-ctrl/src/ci.rs), [`crates/infra-ui/`](../crates/infra-ui/) | [`04-infra-ui.md`](./notes/04-infra-ui.md) |
| **15** | **Live `moiric` GCP Deployment & `FabricO11y` Custody Ingestion:** Dual `IPV6_ONLY` `EXTERNAL` + `INTERNAL` ULA subnets (`29` nodes), Service Usage + Compute LRO polling (`lro.rs`), static `/96` injection on `node-ctrl`, Debian 12 boot + data disks, `29/29` converged (`0` poisoned), independent `gcloud` verification & `52`-record `fabric-adapter` Spindle ingest (`258 -> 310`) | Done | `vvttovwt` | [`topology/mod.rs`](../crates/reconciler/src/topology/mod.rs), [`spec.rs`](../crates/gcp-provider/src/spec.rs), [`lro.rs`](../crates/gcp-provider/src/lro.rs), [`executor.rs`](../crates/gcp-provider/src/executor.rs), [`mock_gcp_rest.rs`](../crates/gcp-provider/tests/mock_gcp_rest.rs) | [`05-gcp-ipv6-provider.md`](./notes/05-gcp-ipv6-provider.md) |
| **16** | **VCS Workload Benchmark, `#197` Audit Append & `node-agent-harness` Decommission:** IPv6 `node-vcs` + `GRNB0002` Drive workload (`examples/vcs_workload.rs`: `178 MiB/s` burst read, `29.8x` structured Zstd), `#197` empirical comment, and full live GCP + topology + flake decommission of `node-agent-harness` (`29 -> 26` nodes, `0` drift, Spindle `386/386`) | Done | `vvttovwt` | [`examples/vcs_workload.rs`](../examples/vcs_workload.rs), [`topology/mod.rs`](../crates/reconciler/src/topology/mod.rs), [`invariants.rs`](../crates/reconciler/src/topology/invariants.rs), [`flake.nix`](../flake.nix), [`spec.rs`](../crates/gcp-provider/src/spec.rs) | [`07-substrate-daemons.md`](./notes/07-substrate-daemons.md) |
| **17** | **Footprint Slashing, Lean `quinn-proto` QUIC RPC, Predictive Governor & `~180 KiB` WASM Head:** Cut `infra-ui` binary (`26M→12M`), deps (`1153→491`), idle CPU (`0 Hz` settled/unfocused), & `vcs_workload` Drive re-uploads (`4→0` dedup delta, `2.51x` read burst); added `crates/quic-rpc` (`quinn-proto` streams + RFC 9221 datagrams + Ed25519 SHA-256 pinning), `#![no_std]` `ServiceGovernor`/`FleetGovernor` + Nix cgroup budgets, and embedded `184,491 B` `wasm-head` cockpit served by `node-ctrl` | Done | `vvttovwt` | [`crates/quic-rpc/`](../crates/quic-rpc/), [`governor.rs`](../crates/reconciler/src/governor.rs), [`crates/wasm-head/`](../crates/wasm-head/), [`crates/infra-ui/`](../crates/infra-ui/), [`crates/node-ctrl/`](../crates/node-ctrl/), [`nix/nodes/`](../nix/nodes/) | [`09-footprint-quic-wasm-governor.md`](./notes/09-footprint-quic-wasm-governor.md) |
| **18** | **Live GCP `moiric` `wg0` Mesh, Canonical `FabricO11y` (`:17440`) & Hallmark × Leptos `0.8.23` (`tachys`) Cockpit:** Converged zero-public-SSH IPv6 WireGuard `wg0` mesh (`fd10:100::{1,2,4,20}`, `accept_ra=2`), canonical `node-observability` `fabric-server` `:17440` + `systemd-socket-proxyd` with 3 advancing spindle origins (`0` forwarding errors), `crates/cockpit-leptos` SSR/CSR Hallmark web cockpit (`847,096 B` `wasm-opt -Oz` bundle embedded in `node-ctrl`), and independent Opus 5.5 Medium / Sonnet 5.5 High cross-reviews (`GO`) | Done | `vvttovwt` | [`scripts/bootstrap-gcp-mesh.sh`](../scripts/bootstrap-gcp-mesh.sh), [`crates/cockpit-leptos/`](../crates/cockpit-leptos/), [`crates/fabric-telemetry/src/query_client.rs`](../crates/fabric-telemetry/src/query_client.rs), [`crates/node-ctrl/src/web_head.rs`](../crates/node-ctrl/src/web_head.rs), [`tests/substrate_e2e.rs`](../tests/substrate_e2e.rs) | [`10-gcp-mesh-leptos-hallmark.md`](./notes/10-gcp-mesh-leptos-hallmark.md) |
| **19** | **Local `age` Vault & GCE Shielded vTPM 2.0 (`systemd-creds`) Secrets Automation:** Pure-Rust `#![forbid(unsafe_code)]` [`crates/secrets`](../crates/secrets/) (`age 0.12.1`, `zeroize`, `ring`, `blake3`) + `green-infra secrets {init,status,set,sync,rotate,audit}` enforcing zero-trust node placement and receiver-first (`node-observability` -> `ctrl`/`vcs`) `wg0` stdin sync; Debian 12 air-gapped `libtss2` `.deb` relay unlocking live `host+tpm2` `LoadCredentialEncrypted=` sealing across all 3 `moiric` VMs (`--vtpm2-smoke` cross-host rejection pass); metadata-only `SecretsPosture` in `node-ctrl` `/v1/telemetry` & Hallmark `cockpit-leptos` | Done | `vvttovwt` | [`crates/secrets/`](../crates/secrets/), [`crates/reconciler/src/cli_secrets.rs`](../crates/reconciler/src/cli_secrets.rs), [`src/secrets_cmd.rs`](../src/secrets_cmd.rs), [`crates/node-ctrl/src/secrets_posture.rs`](../crates/node-ctrl/src/secrets_posture.rs), [`scripts/bootstrap-gcp-mesh.sh`](../scripts/bootstrap-gcp-mesh.sh) | [`11-local-age-vault-vtpm-secrets.md`](./notes/11-local-age-vault-vtpm-secrets.md) |
| **20** | **Thin Personal Stitcher Composing 5 Upstream Platform Repos (`Nomos`, `FabricO11y`, `Hephaestus`, `Metron`, `Jacquard`):** Retired legacy `crates/wasm-head` (`/app.wasm` removed) and duplicated `crates/iso-diagram` + `crates/cockpit-leptos` (`17 -> 14` workspace members); wired Git pins in [`Cargo.toml`](../Cargo.toml), local `[patch]` overrides in [`.cargo/config.toml`](../.cargo/config.toml), and 5 upstream flake inputs in [`flake.nix`](../flake.nix); thinned `fabric-telemetry` (`fabric-client`), `secrets` (`nomos-cipher-age-vtpm`), `drive-store` (`hephaestus-{core,store,store-object,store-sqlite}`), and upgraded `agent-harness` from `bwrap` to `metron-sandbox` (Wasmtime 51 AOT + Landlock/seccomp + sealed `memfd` `metron-jail`); preserved `core` zero-alloc Sans-I/O & `substrate_e2e` gates | Done | `tutrlvqr` | [`Cargo.toml`](../Cargo.toml), [`.cargo/config.toml`](../.cargo/config.toml), [`flake.nix`](../flake.nix), [`src/bin/metron_jail.rs`](../src/bin/metron_jail.rs), [`crates/agent-harness/`](../crates/agent-harness/), [`crates/drive-store/`](../crates/drive-store/), [`crates/fabric-telemetry/`](../crates/fabric-telemetry/), [`crates/secrets/`](../crates/secrets/) | [`12-multi-repo-split.md`](./notes/12-multi-repo-split.md) |
| **21** | **Wave 1+2 Security Hardening, Full Upstream Deduplication & Jacquard `hydrate` Islands (`14 -> 12` workspace members):** Synced all 5 immutable 40-char `rev` pins across `Cargo.toml`/`Cargo.lock`/`flake.nix`/`flake.lock` and cleaned `.cargo/config.toml`; deleted `crates/quic-rpc` (switched `node-ctrl`, `node-vcs`, `infra-ui` to `nomos-protocol-quic::QuicControlNode` enforcing mandatory mutual SHA-256 cert pins, killing the `Option::None` TLS bypass), deleted `crates/gcp-provider` (delegated to `nomos-cloud` + `nomos-cloud-gcp` `GcpCloudAdapter`), deleted duplicate `reconciler/src/{governor,governor_types}.rs` (re-exporting `#![no_std]` `nomos-core::governor`), deleted legacy `infra-ui/src/{graph_iso,graph_layout}.rs` (routing 2D & Iso through `iso-diagram` + `scene_adapter.rs`); replaced `node-ctrl`'s `converged: Mutex<bool>` stub with a real `ReconcilerCore` + WAL + `GcpCloudAdapter` actor, moved `lease.rs` SQLite onto `spawn_blocking`, switched `node-vcs/src/store.rs` to async `hephaestus-store-sqlite::SqliteStore`, replaced stale `bwrap://` with `metron://`; hardened `boundary/src/buf_pool.rs` (`#[repr(align(64))]` slabs), `core/src/timer_wheel.rs` (overflow-safe `drain_l0_bucket` + `u64` occupied bitmasks `O(1)` wakeup), `core/src/sanstun/handshake.rs` (real X25519 Ephemeral+Static `Noise_IKpsk2`, removed `quinn-proto` from `crates/core`), and switched `node-ctrl` Web Head to Jacquard `hydrate` Islands (`239,025 B` `<= 256 KB` WASM + BLAKE3 `ETag`/`304`/`Cache-Control`) | Done | `uvlpyqvo` | [`Cargo.toml`](../Cargo.toml), [`flake.nix`](../flake.nix), [`crates/boundary/src/buf_pool.rs`](../crates/boundary/src/buf_pool.rs), [`crates/core/src/`](../crates/core/src/), [`crates/reconciler/src/lib.rs`](../crates/reconciler/src/lib.rs), [`crates/shell/src/moiric_cloud.rs`](../crates/shell/src/moiric_cloud.rs), [`crates/node-ctrl/src/`](../crates/node-ctrl/src/), [`crates/node-vcs/src/`](../crates/node-vcs/src/), [`crates/infra-ui/src/`](../crates/infra-ui/src/) | [`13-wave1-wave2-sota-hardening.md`](./notes/13-wave1-wave2-sota-hardening.md) |
| **22** | **Daybreak Security Minor-Release Sync (`Nomos` `v0.2.1-alpha.1`, `FabricO11y` `v0.1.1-alpha.2`, `Hephaestus` `v0.1.1-alpha.1`, `Metron` `v0.1.1-alpha.1`, `Jacquard` `v0.1.1-alpha.1`) & Docs Update:** Updated all 5 upstream 40-char `rev` pins in [`Cargo.toml`](../Cargo.toml) and [`flake.nix`](../flake.nix), refreshed [`Cargo.lock`](../Cargo.lock) (`0.2.1-alpha.1`, `0.1.1-alpha.2`, `0.1.1-alpha.1`) and [`flake.lock`](../flake.lock), documented the 6-repo Daybreak security hardening (including `kennedy-mosoti-dev` `v0.1.1-alpha.1`), passed `cargo tree -p core` / `clippy` / workspace + zero-alloc + MTU test gates, and refreshed `~/.local/opt/green-infra` via [`install-local.sh`](../scripts/install-local.sh) | Done | `pnlouolp` | [`Cargo.toml`](../Cargo.toml), [`Cargo.lock`](../Cargo.lock), [`flake.nix`](../flake.nix), [`flake.lock`](../flake.lock), [`docs/PLAN.md`](./PLAN.md) | [`14-daybreak-minor-releases.md`](./notes/14-daybreak-minor-releases.md) |

---

## Architecture Reference (Strict Responsibility Boundaries)

| Node / Tier | Placement & Lifecycle | Owns Exclusively | Forbidden From |
| :--- | :--- | :--- | :--- |
| **`node-cockpit`** | Local Fedora laptop (`wg0: fd10:100::20`, ephemeral) | Interactive Codex/Antigravity CLI, ephemeral `jj` checkouts, Nix flake eval, operator CLI, secret decryption at deploy time | Holding authoritative repos, serving persistent APIs, storing unpushed state |
| **`node-ctrl`** | GCP `e2-small`, 24/7, static external IPv6 (`wg0: fd10:100::1`) | WireGuard hub, upstream LLM keys (`LoadCredential=`), lease-scoped API broker, Task Lease DB, FabricO11y collector, Cloud Batch dispatcher, dead-man Nix rollouts | Storing VCS blobs, running untrusted agent code, compiling Rust/Nix |
| **`node-observability`** | GCP `e2-small` + 30 GB `pd-balanced` SSD, 24/7, internal IPv6 (`wg0: fd10:100::4`) | Canonical FabricO11y `spindle` + `fabric-server` receiver (`:17440` over `wg0` via `systemd-socket-proxyd`), durable `/var/lib/fabrico11y` `redb` + ZSTD Parquet custody | Holding LLM/Drive keys, exposing external public IPv6 ingress |
| **`node-vcs`** | GCP `e2-micro` + 20 GB `pd-balanced` SSD, 24/7 (`wg0: fd10:100::2`) | Authoritative `jj-lib` server (`Backend`, `OpStore`, `OpHeadsStore`, `IndexStore`), `infra-flake` + project repos, `rusqlite` WAL, Drive `fileId` catalog | Compiling code, running CI jobs, storing raw blobs `> 8 KiB` locally |
| **`node-agent-harness`** *(Decommissioned in Step 16)* | Deleted (`moiric` VM & SA removed) | [`crates/agent-harness/`](../crates/agent-harness/) retained as reusable Sans-IO sandbox crate | Zero GCP instances/SAs/peers active (`26`-node cluster) |
| **`node-ci-runner`** | GCP Cloud Batch Spot `e2-standard-4`, scale-to-0 | Ephemeral `tmpfs` workspaces, `cargo clippy` + DST suites + `nix build`, pushing packed `.nar.zst` closures to Drive | Persisting state across runs, holding long-lived credentials |
| **Google Drive (20 TB)** | Google subscription storage, native IPv6 HTTPS | Packed Zstd bundles (`jj` blobs `> 8 KiB`, `.nar.zst` closures), rolling SQLite LTX snapshots, OTel Parquet/JSONL, agent trajectories | Acting as a live POSIX mount (`rclone mount`) or transactional lock manager |

---

## Step-by-Step Build Plan

### Phase 0 — Workspace & Toolchain Bootstrap
- **Goal:** Establish a reproducible Jujutsu + Rust `1.100.0` workspace with `petgraph` and a durable documentation/learning cadence.
- **Verification Gate:** `rustc --version` reports `1.100.0`, `jj status` tracks clean changes, `cargo check` succeeds.
- **Note:** [`docs/notes/00-bootstrap.md`](./notes/00-bootstrap.md)

### Phase 1 — Secure Account Authentication & Secret Boundary
- **1A — GCP ADC Foundation (`node-cockpit`):**
  - Add `google-cloud-auth` + `tokio` and implement a redaction-safe `auth` module and `auth-check` command.
  - Lock down `.gitignore` so key JSONs, `.env` files, and local secret artifacts can never be tracked by `jj`.
  - Establish local Application Default Credentials (`gcloud auth application-default login`) without ever writing raw service account keys to disk.
  - **Verification Gate:** `cargo run -- auth-check` acquires a valid short-lived OAuth2 bearer token via ADC, confirms quota project & token presence without printing secrets, and fails loudly with actionable guidance if ADC is absent.
- **1B — Dedicated GCP Project & Short-Lived SA Impersonation:**
  - Confirm/create the dedicated GCP project and billing alerts (\$25 / \$35 / \$40 thresholds).
  - Create a least-privilege `green-infra-deployer` Service Account and switch local ADC to `--impersonate-service-account` so the laptop uses time-bounded IAM privileges rather than broad owner tokens.
  - **Verification Gate:** `auth-check` succeeds via impersonated credentials (`GREEN_INFRA_IMPERSONATE_SA`).
- **1C — Separate 20 TB Google Drive OAuth2 Boundary:**
  - Why separate: GCP Service Accounts have 0 GB personal My Drive quota; accessing your 20 TB Drive requires a user OAuth2 client scoped strictly to `https://www.googleapis.com/auth/drive.file` (app-created files only—zero read/write access to personal files).
  - **Verification Gate:** Isolated Drive OAuth flow writes and reads back a test file inside a dedicated `green-infra/` app folder using `fileId` directly (zero `files.list` on hot path).

### Phase 2 — Infrastructure Graph Model (`petgraph`) & Dry-Run Planner
- **Goal:** Model the entire cluster as a typed directed acyclic graph (`petgraph::DiGraph`) before creating a single cloud resource.
- **Deliverables:**
  - Typed nodes: `GcpProject`, `VpcNetwork`, `Ipv6Subnet`, `FirewallRule`, `ServiceAccount`, `StaticIpv6Address`, `ComputeInstance`, `PersistentDisk`, `BatchJobTemplate`, `DriveBucketFolder`, `WireGuardPeer`.
  - Architectural invariant checker enforced in unit tests:
    - Acyclic dependency graph (`petgraph::algo::is_cyclic_directed` == false).
    - `node-agent-harness` has `external_ipv6 = false` and zero upstream LLM secret edges.
    - `node-ctrl` is the sole external IPv6 ingress point.
    - Estimated monthly cost stays strictly under \$40.00/mo.
  - Topological apply order (`toposort`) and reverse destroy order + Graphviz DOT export.
- **Verification Gate:** `cargo test` verifies invariants and `cargo run -- plan` prints the deterministic apply DAG and cost summary.

### Phase 3 — Pure-IPv6 GCP Foundation & Compute Provisioner
- **Goal:** Reconcile the `petgraph` plan against live GCP APIs (`google-cloud-compute-v1` + `google-cloud-auth`).
- **Deliverables:**
  - Custom-mode VPC (`IPV6_ONLY` subnet in `us-central1-a`, internal ULA IPv6 `fd20:...`, static external IPv6 for `node-ctrl`).
  - Minimal IPv6 firewall rules (UDP WireGuard ingress on `node-ctrl`; intra-zone VPC rules only between nodes).
  - Per-node attached GCP Service Accounts (zero static key files on VMs; GCE metadata server auth).
  - Idempotent provisioning of `node-ctrl`, `node-vcs` (+ 20 GB `pd-balanced`), and `node-agent-harness`.
- **Verification Gate:** Re-running `cargo run -- apply` is a zero-diff no-op; `node-ctrl` is reachable over native IPv6 and `node-agent-harness` has no public IP.

### Phase 4 — NixOS Flake, WireGuard IPv6 Overlay & Zero-Trust Secrets
- **Goal:** Converge all three persistent VMs to declarative NixOS with an encrypted IPv6 WireGuard mesh (`fd10:100::/64`) and zero-trust secret delivery.
- **Deliverables:**
  - NixOS flake with role modules (`node-ctrl`, `node-vcs`, `node-agent-harness`) and `nixos-anywhere` / `nixos-rebuild` deploy hooks.
  - WireGuard `wg0` (`MTUBytes = "1360"`, `PersistentKeepalive = 25`): `node-ctrl` (`::1`), `node-vcs` (`::2`), `node-agent-harness` (`::3`), `node-cockpit` (`::20`).
  - `sops-nix` / `agenix-rekey` deploying LLM keys solely to `node-ctrl` (`LoadCredential=`) and Drive refresh credential solely to `node-vcs` (`LoadCredential=`).
  - Dead-man switch automatic rollback if `node-ctrl` loses connectivity after a rollout.
- **Verification Gate:** Laptop pings `[fd10:100::1]`, `[fd10:100::2]`, `[fd10:100::3]` over `wg0`; `node-agent-harness` has zero secret files readable.

### Phase 5 — 20 TB Google Drive Packed Store & `node-vcs` SQLite Catalog
- **Goal:** Build the quota-safe, corruption-proof storage engine on top of 20 TB Google Drive over native IPv6 HTTPS.
- **Deliverables:**
  - Native IPv6 Drive v3 client with strict rate-limiting (`<= 3 writes/sec` token bucket, quota-unit tracker well below 325k units/min, exponential backoff on HTTP 403/429, resumable uploads).
  - Content-addressed Zstd bundler (4–32 MiB bundles, BLAKE3 checksums).
  - `rusqlite` WAL catalog (`page_size = 16384`): blobs `<= 8 KiB` stored inline; larger blobs indexed as `(blake3_hash -> gdrive_file_id, bundle_id, byte_offset, byte_len)` with direct `files/{fileId}?alt=media` reads (zero `files.list`).
  - Rolling SQLite LTX snapshot backups to Drive + automated restore test.
- **Verification Gate:** Deterministic simulation / integration test packs 10,000+ small blobs into a single bundle, uploads once, reads back by `fileId`, and survives simulated HTTP 429 + crash recovery.

### Phase 6 — Authoritative `node-vcs` Jujutsu Server
- **Goal:** Run an always-on, IPv6-native `jj-lib` server on `node-vcs` hosting `green-infra`, `infra-flake`, and future repos.
- **Deliverables:**
  - `jj-lib` `Backend`, `OpStore`, `OpHeadsStore`, and `IndexStore` wired to SQLite WAL + Phase 5 packed Drive store.
  - WireGuard-only sync protocol for `node-cockpit` (`[fd10:100::2]`).
  - Push hook notifying `node-ctrl` with `(repo, ChangeId, CommitId)` to trigger CI.
- **Verification Gate:** Fresh ephemeral `jj` clone on `node-cockpit` round-trips commits and large blobs (`> 8 KiB`) through `node-vcs` + Drive with bit-exact BLAKE3 verification.

### Phase 7 — `node-ctrl` Zero-Trust LLM Broker, Lease DB & Observability
- **Goal:** Centralize LLM credentials, task leases, and telemetry on `node-ctrl`.
- **Deliverables:**
  - Lease-scoped HTTP proxy holding upstream provider keys via `LoadCredential=`, validating short-lived task leases, and enforcing per-task rate/spend limits.
  - Task Lease DB (`rusqlite` WAL).
  - **FabricO11y (`v0.1.0-alpha.2`) Observability Plane (`node-observability`):** Dedicated [`nix/nodes/observability.nix`](../nix/nodes/observability.nix) (`[fd10:100::4]:17440`, 30 GB `pd-balanced`) running `spindle` + `fabric-server` canonical receiver (`role = "receiver"`), receiving forwarded telemetry over `wg0` from `role = "collector"` nodes (`node-ctrl`, `node-vcs`, `node-agent-harness`), queried locally by [`crates/fabric-telemetry`](../crates/fabric-telemetry/) (`fabric.cli.v1` JSON) and rendered in [`crates/infra-ui`](../crates/infra-ui/).
- **Verification Gate:** Lease-scoped request succeeds; expired/revoked lease returns HTTP 401/403; `fabric doctor --json` reports `healthy = true` within RSS/FD budgets and `infra-ui --fabric` displays custody frontiers and blame metrics.

### Phase 8 — `node-ci-runner` (Cloud Batch Spot Scale-to-0)
- **Goal:** Fast, disposable CI on Spot `e2-standard-4` VMs costing ~\$0.04/hr and \$0/hr idle.
- **Deliverables:**
  - Cloud Batch dispatcher on `node-ctrl` (cancelling/superseding older in-flight jobs for the same `ChangeId`).
  - Ephemeral `tmpfs` runner executing `jj workspace add --colocate`, `cargo clippy`, DST test suites, and `nix build`.
  - Packed signed `.nar.zst` closure uploads to Google Drive (plus optional Cloudflare R2 10 GB hot binary cache).
- **Verification Gate:** Pushing two rapid revisions to the same `ChangeId` cancels run #1, completes run #2 on a Spot VM, publishes build artifacts, and scales back to 0 VMs.

### Phase 9 — `node-agent-harness` (Sans-IO Rust Agent + `bubblewrap`)
- **Goal:** Run 24/7 autonomous agent experiments on the Always Free `e2-micro` without exposing keys or raw internet egress.
- **Deliverables:**
  - Pure Sans-IO state machine core (deterministically testable with simulated clocks/LLM/tool responses).
  - `bubblewrap` (`bwrap`) isolated tool execution shell.
  - LLM calls routed exclusively through `node-ctrl` leases; VCS mutations strictly via `jj`; trajectory logs archived to Drive.
- **Verification Gate:** Submit a task from `node-cockpit`, close laptop lid, and retrieve the completed `jj` change + trajectory archive upon reconnect.

---

## Working Convention (Every `jj` Change)

1. Start each milestone with `jj new -m "<type>(<scope>): <summary>"`.
2. Record the new Change ID in the **Live Implementation Ledger** above.
3. Add or update the corresponding learning note in `docs/notes/NN-<topic>.md` with:
   - What we built and why (key tradeoffs & invariants).
   - How to inspect and verify it (`jj show <change-id>`, `cargo test`, CLI commands).
   - Reference links (official docs, crates, specs).
4. Run verification checks before moving to the next change.
