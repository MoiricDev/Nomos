# 09 — Footprint Reduction, Lean `quinn-proto` QUIC RPC, Predictive Governor & WASM Web Head

- **Jujutsu Change ID:** `vvttovwt`
- **Entry Points:** [`crates/reconciler/src/governor.rs`](../../crates/reconciler/src/governor.rs), [`crates/quic-rpc/`](../../crates/quic-rpc/), [`crates/wasm-head/`](../../crates/wasm-head/), [`crates/infra-ui/`](../../crates/infra-ui/), [`crates/node-ctrl/`](../../crates/node-ctrl/), [`crates/drive-store/`](../../crates/drive-store/), [`crates/node-vcs/`](../../crates/node-vcs/), [`scripts/build-wasm-head.sh`](../../scripts/build-wasm-head.sh)

## What We Built & Why

### 1. Workspace, UI & Storage Footprint Reduction
- **Zero-Hz Idle Cockpit (`crates/infra-ui`):** Stopped continuous `33 ms` polling when idle. `SimulationEngine::ambient_traffic` now defaults to `false` with an explicit `has_active_work()` signal, `window::events()` tracks focus (`Focused`/`Unfocused`) in [`runtime_gov.rs`](../../crates/infra-ui/src/runtime_gov.rs), and subscriptions drop to **0 Hz** when settled, unfocused, or off the `FabricO11y`/`Logs` tabs.
- **Software-Rasterized Default (`crates/infra-ui/Cargo.toml`):** Switched `iced` to `default-features = false` (`tiny-skia` software canvas instead of unconditional `wgpu`/`naga`/`ash`/`zbus`), moved `sim-live` off `default`, enabled `quic-remote` by default, and cut `rt-multi-thread` in favor of `tokio` `current_thread` across `infra-ui`, `node-ctrl`, `node-vcs`, and root `green-infra`.
- **Measured Footprint Wins:**
  - `target/release/infra-ui`: **`26,232,352 B` (`26M`) → `11,558,080 B` (`12M`)** (**`-55.9%`** binary size) and dependency graph **`1,153 → 491`** lines (**`-57.4%`**).
  - `node-vcs` under release `vcs_workload`: `Threads` **`13 → 1`**, `VmSize` **`825,316 → 22,116 KiB`**, `VmRSS` **`17,680 → 13,420 KiB`**, `boot_ready_us` **`65,726 → 16,829 us`**.
- **Storage Deduplication & Atomic Batching (`crates/drive-store`, `crates/node-vcs`):**
  - Added fast `DriveCatalog::contains` (`SELECT 1`) + `BundleAccumulator::contains`/`peek_blob`/`push_prehashed` (splitting frame codec helpers into [`bundler_frames.rs`](../../crates/drive-store/src/bundler_frames.rs)).
  - Removed eager per-blob `flush_bundle()` calls from `VcsStore::put_blob`, buffering staged blobs into one `GRNB0002` bundle flushed atomically inside `record_push()` (plus `POST /v1/flush`).
  - Re-running the identical `6`-commit `vcs_workload` cut `dedup_packed_drive_delta` from **`4 → 0`**, Drive uploads from **`9 → 5`**, `put_packed_latency` avg from **`2,659 → 482 us`** (**`5.5x`**), clean clone from **`7.96 → 3.09 ms`** (**`2.58x`**), and 60-read burst throughput from **`178.04 → 447.74 MiB/s`** (**`2.51x`**).
- **2-Call Fast Telemetry (`FabricClient::collect_fast()`):** Reduces routine daemon polling from `5` `fabric` CLI invocations to `2` (`snapshot` + `custody`), keeping `node-ctrl` at `Threads: 1` and `9,900 KiB` `VmRSS` in live smoke testing.

### 2. Lean `quinn-proto` QUIC Control Plane (`crates/quic-rpc`)
- Built directly over `quinn-proto` + `quinn-udp` + `rustls` + `ring` (`96` total dep lines, **0** new crates in `Cargo.lock`, `#![forbid(unsafe_code)]`).
- [`cert.rs`](../../crates/quic-rpc/src/cert.rs): Pure-Rust Ed25519 keygen and RFC 5280 X.509 v3 DER certificate builder with SHA-256 fingerprint pinning (`PinnedFingerprintVerifier`, ALPN `green-infra-quic/1`), clamping MTU to `1420 B` via `green_core::quic_adapter::build_transport_config(1420)` plus `64 KiB` RFC 9221 datagram buffers.
- [`frame.rs`](../../crates/quic-rpc/src/frame.rs), [`udp_bridge.rs`](../../crates/quic-rpc/src/udp_bridge.rs), [`server.rs`](../../crates/quic-rpc/src/server.rs), [`client.rs`](../../crates/quic-rpc/src/client.rs): Bidirectional multiplexed RPC streams (`Health`, `GetSnapshot`, `PostDiff`, `PostReconcile`, `GetGovernor`, `GetTelemetry`, `CiPush`, `PushSample`) alongside unreliable RFC 9221 telemetry/directive datagrams.
- Wired into `node-ctrl` (`--quic-bind [fd10:100::1]:8443`), `node-vcs` (`--ctrl-quic`), and `infra-ui` ([`RemoteQuicBackend`](../../crates/infra-ui/src/quic_backend.rs) via `quic://[addr]:port?fp=<sha256>`), plus [`nix/nodes/ctrl.nix`](../../nix/nodes/ctrl.nix) (`wg0` UDP `8443`).

### 3. Predictive Resource Governor (`crates/reconciler::governor`)
- `#![no_std]`, `#![forbid(unsafe_code)]`, zero heap allocations in `ServiceGovernor::observe()` across a fixed `16`-sample ring buffer per `ServiceClass` (`ControlPlane`, `VcsStorage`, `Observability`, `AgentSandbox`, `CockpitUi`).
- Computes integer `i128` OLS memory slope (`eta_mem_high_secs`, `eta_oom_secs`), EWMA CPU, Linux PSI peak (`cpu`/`memory`/`io`), QUIC RTT + ECN CE congestion score, and `spindle_lag`, producing tiered actions (`Nominal` → `Elevated` → `Constrained` → `Critical`) guarded by `3`-sample calm hysteresis.
- Enforced server-side in [`GovernorHub`](../../crates/node-ctrl/src/governor_svc.rs) (adaptive poll cadence and `AgentSandbox Critical` HTTP `503` pre-OOM admission gate on `/v1/leases`) and backed by systemd cgroup v2 limits in `nix/nodes/{ctrl,vcs,observability}.nix`.

### 4. Small Embedded WASM Head (`crates/wasm-head`)
- Compiled with `[profile.wasm-release]` (`opt-level = "s"`, `lto = "fat"`, `panic = "abort"`, `strip = "symbols"`) via [`scripts/build-wasm-head.sh`](../../scripts/build-wasm-head.sh) into [`crates/node-ctrl/assets/wasm_head.wasm`](../../crates/node-ctrl/assets/wasm_head.wasm) (**`184,491 B` / `~180 KiB`**, valid `\0asm` header, `36` dep lines).
- Ingests live cluster snapshots (`/v1/snapshot`), FabricO11y telemetry (`/v1/telemetry`), governor directives (`/v1/governor`), and live Server-Sent Events (`/v1/events`) to compute deterministic SVG topology geometry, sparklines, and predictive governor cards inside [`crates/node-ctrl/src/web_head.rs`](../../crates/node-ctrl/src/web_head.rs) with CSP, `nosniff`, `DENY`, `same-origin` CORP, `strict-origin-when-cross-origin`, and `Permissions-Policy` headers.

## How to Inspect & Verify

```bash
# Build 180 KiB WASM head cleanly offline (uses rustc 1.100.0 wasm32-unknown-unknown sysroot)
./scripts/build-wasm-head.sh

# Re-verify governor, QUIC RPC, drive dedup/batch, node-ctrl WASM+QUIC, and full IPv6 E2E
cargo test --workspace --offline --target-dir target
cargo test -p infra-ui --features sim-live --offline --target-dir target
cargo test -p core --release --offline --target-dir target
cargo clippy --workspace --all-targets --offline --target-dir target -- -D warnings
```
