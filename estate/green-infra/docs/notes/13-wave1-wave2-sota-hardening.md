# Note 13 — Wave 1+2 Security Hardening, Full Upstream Deduplication & Jacquard `hydrate` Islands (Step 21)

- **Milestone:** Step 21 (`jj` Change ID `uvlpyqvo`, child of Step 20 `tutrlvqr c9112cff`)
- **Goal:** Sync all 5 upstream platform repositories to their Batch 1 + Batch 2 hardened tips, eliminate all 6 remaining local duplications (`14 -> 12` workspace members), fix P0 security/runtime/dataplane bugs across `boundary`, `core`, `node-ctrl`, and `node-vcs`, and upgrade the `node-ctrl` Web Head to Jacquard Leptos `0.8.23` `hydrate` Islands (`<= 256 KiB` WASM + strong BLAKE3 `ETag` / `304 Not Modified`).

---

## 1. Immutable 40-Char Upstream Pins (`Cargo.toml`, `Cargo.lock`, `flake.nix`, `flake.lock`)

| Repository | Immutable 40-Char Tip `rev` | Consumed Upstream Crates |
| :--- | :--- | :--- |
| **`kmosoti/Nomos`** | `ed2d682cf0bff7f67c7cd9eaab729f55ea184eb8` | `nomos-core`, `nomos-cipher`, `nomos-cipher-age-vtpm`, `nomos-protocol`, `nomos-protocol-quic`, `nomos-cloud`, `nomos-cloud-gcp` |
| **`kmosoti/FabricO11y`** | `456d24a0b7c2d295aca98f9f798d147e700f85ac` | `fabric-client` (`toml = 1.1.8` harmonized in `Cargo.lock`) |
| **`kmosoti/Hephaestus`** | `e7475825136f7743160a14fb921bf68320fbd961` | `hephaestus-core`, `hephaestus-store`, `hephaestus-store-object`, `hephaestus-store-sqlite` |
| **`kmosoti/Metron`** | `6228efaf533dcda7858b8841e81d46f364d7eded` | `metron-sandbox` (fail-closed `NamespacePolicy::Require` + `allow_unix_sockets: false`) |
| **`kmosoti/Jacquard`** | `feb7dc228a0d761129e969abd2aa02dfb3611994` | `iso-diagram`, `cockpit-leptos` (`ssr` on host, `hydrate` Islands on `wasm32`) |

Dead unused `[patch]` entries (`metron-wasm-aot-loader`, `telemetry-scene`, `cockpit-wiki`) were removed from [`.cargo/config.toml`](../../.cargo/config.toml), and `nix flake update` + `nix eval .#upstreamPlatform` verified all 5 flake locks cleanly.

---

## 2. Eliminated Duplications (`14 -> 12` Workspace Members)

1. **Deleted `crates/quic-rpc/`:** Replaced across [`crates/node-ctrl`](../../crates/node-ctrl/), [`crates/node-vcs`](../../crates/node-vcs/), [`crates/infra-ui`](../../crates/infra-ui/), and [`tests/substrate_e2e.rs`](../../tests/substrate_e2e.rs) with `Nomos`'s `nomos-protocol-quic::QuicControlNode` enforcing **mandatory mutual SHA-256 certificate pinning** (eliminating the `Option::None` TLS bypass in `node-vcs/src/server.rs` and rejecting missing `fp=` pins in `infra-ui`).
2. **Deleted `crates/gcp-provider/`:** Replaced in [`src/main.rs`](../../src/main.rs) and [`crates/node-ctrl`](../../crates/node-ctrl/) with `Nomos`'s `nomos-cloud` + `nomos-cloud-gcp` (`GcpCloudAdapter`), keeping only thin personal `moiric` topology/Spot-Batch spec builders in [`crates/shell/src/moiric_cloud.rs`](../../crates/shell/src/moiric_cloud.rs).
3. **Deleted `crates/reconciler/src/{governor,governor_types}.rs`:** [`crates/reconciler/src/lib.rs`](../../crates/reconciler/src/lib.rs) (`#![no_std]`, `#![forbid(unsafe_code)]`) now re-exports `nomos_core::governor` directly; `node-ctrl` and `infra-ui` consume the unified Holt-Winters + 16-sample OLS + Gradient2 governor.
4. **Deleted `crates/infra-ui/src/{graph_iso.rs, graph_layout.rs}`:** Both 2.5D Isometric and 2D Orthogonal views in `infra-ui` now render and hit-test straight from Jacquard's `iso-diagram::CompiledLayout` via [`scene_adapter.rs`](../../crates/infra-ui/src/scene_adapter.rs) and [`view_graph_2d.rs`](../../crates/infra-ui/src/view_graph_2d.rs).
5. **Switched `crates/node-vcs/src/store.rs` to `hephaestus-store-sqlite::SqliteStore`:** Removed `rusqlite` from `node-vcs`; `refs` persistence now runs asynchronously over `tokio::task::spawn_blocking` via `CatalogStore::{upsert_ref, list_refs}` with zero blocking `Mutex<Connection>` in async handlers. Also updated [`crates/drive-store/src/catalog.rs`](../../crates/drive-store/src/catalog.rs) to await `SqliteStore` natively (removing the synchronous noop-waker shim).
6. **Replaced `node-ctrl` stub + blocking SQLite + stale `bwrap://`:**
   - Replaced `converged: Mutex<bool>` in [`crates/node-ctrl/src/server.rs`](../../crates/node-ctrl/src/server.rs) with [`ReconcilerActorHandle`](../../crates/node-ctrl/src/reconciler_actor.rs) driving real `green_reconciler::ReconcilerCore` + Group-Commit WAL + `GcpCloudAdapter`.
   - Moved all `rusqlite` operations in [`crates/node-ctrl/src/lease.rs`](../../crates/node-ctrl/src/lease.rs) onto `tokio::task::spawn_blocking`.
   - Replaced stale `bwrap://fd10:100::3/sandbox` with `metron://fd10:100::3/sandbox` in [`crates/node-ctrl/src/governor_svc.rs`](../../crates/node-ctrl/src/governor_svc.rs) and [`crates/infra-ui/src/ui_forwarder.rs`](../../crates/infra-ui/src/ui_forwarder.rs).

---

## 3. Dataplane & Web Head P0 Hardening

- **`crates/boundary/src/buf_pool.rs` (`#![no_std]`, `#![forbid(unsafe_code)]`, zero deps):** Wrapped single-packet (`2048 B`) and GSO (`65536 B`) slots in `#[repr(align(64))]` safe structs, guaranteeing 64-byte cache-line alignment verified by unit test.
- **`crates/core/src/timer_wheel.rs`:** Fixed `drain_l0_bucket` to check `!out.is_full()` *before* deactivating/releasing slots so overflow timers (`Rekey`/`Keepalive`) remain armed in the current bucket across passes, and replaced the 256-slot linear scan in `next_wakeup_ns()` with `occupied: [u64; 4]` bitmasks (`trailing_zeros`) + `O(1)` cached `min_deadline_ns` ([`crates/core/tests/timer_wheel.rs`](../../crates/core/tests/timer_wheel.rs)).
- **`crates/core/src/sanstun/handshake.rs` + `handshake_crypto.rs`:** Replaced static BLAKE3 key derivation with real pure-Rust `x25519-dalek` Ephemeral+Static `Noise_IKpsk2` + `zeroize` and removed `quinn-proto` from `crates/core/Cargo.toml` while preserving `cargo tree -p core` (zero `tokio`/`rayon`/`quinn-udp`/`arc-swap`) and `CoreEngine::poll` `alloc_count == 0`.
- **Jacquard `hydrate` Islands Web Head ([`scripts/build-wasm-head.sh`](../../scripts/build-wasm-head.sh), [`crates/node-ctrl/src/web_head.rs`](../../crates/node-ctrl/src/web_head.rs)):** Switched `cockpit-leptos` WASM build from `--features csr` (`~847 KiB`) to `--no-default-features --features hydrate` (`239,025 B`, `<= 256,000 B` gate), serving `<HydrationScripts options islands=true/>` in place with zero CSR DOM wipe plus strong BLAKE3 `ETag`, `If-None-Match` -> `304 Not Modified`, and `Cache-Control` on `/pkg/*`.

---

## 4. Verification Gates

```sh
# 1. Core boundary gate (zero tokio/rayon/quinn-udp/arc-swap)
cargo tree -p core

# 2. Strict lint & full workspace test suite (inside agent-build.slice)
CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2 TMPDIR=/data/tmp \
  systemd-run --user --scope --slice=agent-build.slice --collect -- \
  nice -n 15 ionice -c 2 -n 7 cargo clippy --workspace --all-targets -- -D warnings

CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2 TMPDIR=/data/tmp \
  systemd-run --user --scope --slice=agent-build.slice --collect -- \
  nice -n 15 ionice -c 2 -n 7 cargo test --workspace

# 3. Nix flake check, atomic local install, and live GCP vTPM2 secrets audit
nix eval --json .#upstreamPlatform
./scripts/install-local.sh
~/.local/bin/green-infra secrets audit --vtpm2-smoke
```
