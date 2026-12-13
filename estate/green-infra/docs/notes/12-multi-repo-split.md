# Note 12 — Multi-Repo Platform Split & Thin `green-infra` Stitcher (Step 20)

- **Milestone:** Step 20 (`jj` Change ID `tutrlvqr`, child of Milestone 19 `vvttovwt 7036a56e`)
- **Goal:** Decompose reusable infrastructure, observability, storage, sandbox, and cockpit subsystems out of private `green-infra` into 6 public Apache-2.0 repositories while turning `green-infra` into a thin personal `moiric` deployment stitcher.

---

## 1. Public Platform Repositories & Stacked PR Links

Every reusable engine now lives in its own focused public repository with Rust `1.100.0`, `#![forbid(unsafe_code)]`, SHA-pinned GitHub Actions, and SLSA release pipelines:

| Repository | Scope & Consumed Crates | Stacked PRs (`@kennmosoti-maker`) | Native Stack & Immutable Tip `rev` |
| :--- | :--- | :--- | :--- |
| **[`kmosoti/Nomos`](https://github.com/kmosoti/Nomos)** | Pure-IPv6 WireGuard dataplane, pinned QUIC, GCP REST/LRO, `age` X25519 + vTPM 2.0 secrets (`nomos-core`, `nomos-cipher`, `nomos-cipher-age-vtpm`, `nomos-mesh-wireguard`, `nomos-protocol-quic`, `nomos-cloud`, `nomos-cloud-gcp`) | [#54](https://github.com/kmosoti/Nomos/pull/54) → [#55](https://github.com/kmosoti/Nomos/pull/55) → [#56](https://github.com/kmosoti/Nomos/pull/56) → [#57](https://github.com/kmosoti/Nomos/pull/57) → [#58](https://github.com/kmosoti/Nomos/pull/58) | Stack `#60` (`0be2b7b287360c9cacda4ddde52c2d5f9ffcde2d`) |
| **[`kmosoti/FabricO11y`](https://github.com/kmosoti/FabricO11y)** | Linux observability, Spindle durable custody, `fabric.cli.v1` zero-UI async client (`fabric-client`) & NixOS remote proxy module | [#205](https://github.com/kmosoti/FabricO11y/pull/205) → [#206](https://github.com/kmosoti/FabricO11y/pull/206) → [#207](https://github.com/kmosoti/FabricO11y/pull/207) → [#208](https://github.com/kmosoti/FabricO11y/pull/208) → [#209](https://github.com/kmosoti/FabricO11y/pull/209) | Stack `#210` (`e44e18ab81cd25429fc043959ff004a47e44c796`) |
| **[`kmosoti/Hephaestus`](https://github.com/kmosoti/Hephaestus)** | Authoritative Jujutsu (`jj`) storage, `GRNB0002` framed Zstd bundler, `drive.file` PKCE FSM, quota governor, SQLite WAL/LTX catalog, and `object_store` + Drive CAS (`hephaestus-core`, `hephaestus-store`, `hephaestus-store-object`, `hephaestus-store-sqlite`) | [#9](https://github.com/kmosoti/Hephaestus/pull/9) → [#10](https://github.com/kmosoti/Hephaestus/pull/10) → [#11](https://github.com/kmosoti/Hephaestus/pull/11) → [#12](https://github.com/kmosoti/Hephaestus/pull/12) | Stack `#13` (`5ac88dd670de615daf6d328b433fd6c3e1421788`) |
| **[`kmosoti/Metron`](https://github.com/kmosoti/Metron)** | Two-lane zero-bubblewrap agent sandbox (`metron-sandbox`, `metron-wasm-aot-loader`), `rmcp` bridge, and HTTP/local model providers | [#64](https://github.com/kmosoti/Metron/pull/64) → [#65](https://github.com/kmosoti/Metron/pull/65) → [#66](https://github.com/kmosoti/Metron/pull/66) → [#67](https://github.com/kmosoti/Metron/pull/67) → [#68](https://github.com/kmosoti/Metron/pull/68) → [#69](https://github.com/kmosoti/Metron/pull/69) → [#70](https://github.com/kmosoti/Metron/pull/70) | Stack `#71` (`660de6e564dede0b209523d1db134fa304b948e5`) |
| **[`kmosoti/Jacquard`](https://github.com/kmosoti/Jacquard)** | `products/cockpit` UI foundation: zero-dep 2.5D eDSL (`iso-diagram`), JSON telemetry projector (`telemetry-scene`), Markdown/Mermaid wiki (`cockpit-wiki`), and Hallmark × Leptos `0.8.23` Islands/SSR+CSR web cockpit (`cockpit-leptos`) | [#6](https://github.com/kmosoti/Jacquard/pull/6) → [#7](https://github.com/kmosoti/Jacquard/pull/7) → [#8](https://github.com/kmosoti/Jacquard/pull/8) → [#9](https://github.com/kmosoti/Jacquard/pull/9) | Stack `#10` (`b2c837c68ade29a485969c67c2c54cc5a9126b8b`) |
| **[`kmosoti/kennedy-mosoti-dev`](https://github.com/kmosoti/kennedy-mosoti-dev)** | Public portfolio & interactive 2.5D cockpit showcase bays composing Jacquard `iso-diagram`, `cockpit-wiki`, and Hallmark × Leptos SSR/Islands | [#5](https://github.com/kmosoti/kennedy-mosoti-dev/pull/5) → [#6](https://github.com/kmosoti/kennedy-mosoti-dev/pull/6) | Stack `#7` (`5d66c9707a011b5765a03d0366910e1da64baef9`) |

---

## 2. Dual-Identity Governance (`@kennmosoti-maker` + Native GitHub Rulesets)

To separate automated/agent authoring from human merge & release authority without weakening branch integrity:

1. **Strict Role Split:** `@kennmosoti-maker` holds strictly `write` (`push`) permission across all 6 public repositories (never `admin`), pushing stacked branches over HTTPS via `gh auth git-credential` and opening stacked PRs (`01 -> main`, `02 -> 01`, ...). `@kmosoti` retains `admin` ownership and sole human `CODEOWNERS` review approval.
2. **Active Native Rulesets (`main` + `refs/tags/v*`):**
   - `main` ruleset (`enforcement: active`, `bypass_actors: []`): blocks deletion and non-fast-forward pushes, requires linear history, rebase-only merges (`allow_merge_commit=false`, `allow_squash_merge=false`, `allow_rebase_merge=true`, `delete_branch_on_merge=true`), 1 approving `CODEOWNERS` review, stale-review dismissal on push, review-thread resolution, and exact CI status checks.
   - `release tags` ruleset (`target: tag`, `include: ["refs/tags/v*"]`): blocks deletion and non-fast-forward rewrites on version tags so SLSA provenance attestations remain immutable.
3. **Zero-Leak History Hygiene:** Before opening `Jacquard` publicly, orphaned history objects were quarantined cleanly by renaming the private pre-scrub repository and recreating a clean public `kmosoti/Jacquard` from clean base `2e4382d0`, verified with unauthenticated HTTP 404 checks.

---

## 3. Sandbox Upgrade: `Wasmtime 51 (AOT) + Landlock + seccomp` (Zero Bubblewrap)

In Step 20, `crates/agent-harness` retired `/usr/bin/bwrap` (`bubblewrap`) and switched to upstream **`metron-sandbox`** from [`kmosoti/Metron`](https://github.com/kmosoti/Metron):

- **Lane B (`native_jail`):** Executes agent tools through the 9-line `metron-jail` trampoline ([`src/bin/metron_jail.rs`](../../src/bin/metron_jail.rs)) using unprivileged `systemd-run --user --collect` cgroup v2 (`MemoryMax`, `MemorySwapMax=0`, `TasksMax`, `CPUQuota`, `LimitFSIZE`, disk-backed scratch enforcement), `prctl(PR_SET_NO_NEW_PRIVS, 1)`, `landlock 0.4.8` (ABI v3..v6 filesystem allowlist + TCP deny + IPC scope isolation), `seccompiler 0.5.0` (blocking `AF_INET`/`AF_INET6`/`AF_NETLINK`/`io_uring`), and direct sealed `memfd` execution (`/proc/self/fd/<n>` with `O_NOFOLLOW` symlink canonicalization).
- **Lane A (`wasm_aot`):** Re-exports `metron_sandbox::{LaneARequest, LaneALimits, PINNED_WASMTIME_VERSION, run_lane_a_jail}` (`wasmtime 51.0.0` AOT with the `<80`-line `metron-wasm-aot-loader` isolated behind `W^X` `deny_prot_exec` seccomp confinement).
- Verified end-to-end in [`tests/substrate_e2e.rs`](../../tests/substrate_e2e.rs) (minting a `node-ctrl` lease, running an isolated tool inside `metron-jail` with zero `CREDENTIALS_DIRECTORY` leakage, and verifying HTTP 401 rejection after lease revocation).

---

## 4. Thin Stitcher Topology in `green-infra`

`green-infra` now composes the 5 upstream platform repos via Git dependencies in [`Cargo.toml`](../../Cargo.toml), local sibling `[patch]` overrides in [`.cargo/config.toml`](../../.cargo/config.toml) (preserving `~/.cargo/config.toml`'s `/data/cargo-target` and `jobs = 2`), and upstream flake inputs in [`flake.nix`](../../flake.nix):

- **Retired Completely:**
  - `crates/wasm-head/` deleted; `/app.wasm` route and `crates/node-ctrl/assets/{wasm_head.wasm,app.js}` removed. `node-ctrl` serves Jacquard's Hallmark × Leptos `0.8.23` SSR shell, `cockpit_leptos::bundled_stylesheet()`, and `/pkg/cockpit_leptos{,_bg.wasm}` exclusively.
  - [`scripts/build-wasm-head.sh`](../../scripts/build-wasm-head.sh) resolves upstream `cockpit-leptos` dynamically via `cargo metadata` and compiles to `${CARGO_TARGET_DIR:-/data/cargo-target}`.
- **Removed Duplicated Local Crates (`17 -> 14` workspace members):**
  - `crates/iso-diagram/` → replaced directly by upstream Jacquard `iso-diagram`.
  - `crates/cockpit-leptos/` → replaced directly by upstream Jacquard `cockpit-leptos` (+ `telemetry-scene`, `cockpit-wiki`).
- **Thinned Personal `moiric` Adapters:**
  - [`crates/fabric-telemetry/`](../../crates/fabric-telemetry/): deleted duplicated `client.rs`, `query_client.rs`, `schema.rs`, `schema_ext.rs`; re-exports upstream `FabricO11y` `fabric-client` and retains only the thin `iso-diagram` topology/mock glue.
  - [`crates/secrets/`](../../crates/secrets/): deleted duplicated `vault_io.rs` and direct `age` crypto; delegates `age` X25519 vault storage & integrity checks to upstream `Nomos` `nomos-cipher` + `nomos-cipher-age-vtpm` (`AgeVtpmVault`) while keeping personal `moiric` node-role placement (`fd10:100::{1,2,3,4}`) and SSH vTPM 2.0 sealing.
  - [`crates/drive-store/`](../../crates/drive-store/): deleted duplicated `bundler.rs`, `bundler_frames.rs`, `oauth.rs`, `quota.rs`, and raw SQLite/HTTP logic; delegates to upstream `Hephaestus` `hephaestus-core`, `hephaestus-store`, `hephaestus-store-object` (`PackedCasEngine`, `GoogleDriveStore`), and `hephaestus-store-sqlite` (`SqliteStore`, `HLTX0001` LTX snapshots).
  - [`crates/agent-harness/`](../../crates/agent-harness/): replaced `bwrap` with upstream `Metron` `metron-sandbox`.
- **Preserved Invariants & Personal Deployment Assets:**
  - [`crates/boundary/`](../../crates/boundary/), [`crates/core/`](../../crates/core/) (zero-alloc Sans-I/O, zero `tokio`/`rayon`/`quinn-udp`/`arc-swap`), [`crates/reconciler/`](../../crates/reconciler/), [`crates/shell/`](../../crates/shell/), [`crates/infra-ui/`](../../crates/infra-ui/), [`crates/node-ctrl/`](../../crates/node-ctrl/), [`crates/node-vcs/`](../../crates/node-vcs/), [`nix/nodes/`](../../nix/nodes/), [`scripts/bootstrap-gcp-mesh.sh`](../../scripts/bootstrap-gcp-mesh.sh), [`scripts/install-local.sh`](../../scripts/install-local.sh), and [`tests/substrate_e2e.rs`](../../tests/substrate_e2e.rs) remain intact.

---

## 5. Verification Commands

```sh
# Boundary gate: zero tokio / rayon / quinn-udp / arc-swap in crates/core
cargo tree -p core

# Lint & full workspace tests (inside agent-build.slice)
systemd-run --user --scope --slice=agent-build.slice --collect -- \
  nice -n 15 ionice -c 2 -n 7 env CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2 TMPDIR=/data/tmp \
  cargo clippy --workspace --all-targets -- -D warnings

systemd-run --user --scope --slice=agent-build.slice --collect -- \
  nice -n 15 ionice -c 2 -n 7 env CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2 TMPDIR=/data/tmp \
  cargo test --workspace

# Nix flake evaluation & atomic local installation
nix eval .#clusterMeta --json
nix eval .#upstreamPlatform --json
./scripts/install-local.sh
~/.local/bin/green-infra secrets audit --vtpm2-smoke
```
