# 07 — Cluster Substrate Daemons (`node-ctrl`, `node-vcs`, `agent-harness`)

- **Jujutsu Change ID:** `rwyoxrkp`
- **Crates:** [`crates/node-ctrl`](../../crates/node-ctrl/Cargo.toml), [`crates/node-vcs`](../../crates/node-vcs/Cargo.toml), [`crates/agent-harness`](../../crates/agent-harness/Cargo.toml)

## What We Built & Why

All three persistent GCP cluster nodes are implemented as lean, headless pure-Rust binaries (zero GUI dependencies, strict `#![forbid(unsafe_code)]`, every module `<= 267` LOC) adhering to the strict responsibility boundaries in [`docs/PLAN.md`](../PLAN.md):

1. **`crates/node-ctrl` (Control Hub, `e2-small`, `wg0: fd10:100::1`):**
   - `lease.rs` (204 LOC): Pure `MonoTime` lease validation + `rusqlite` WAL `LeaseStore` persisting only BLAKE3 hashes of bearer tokens; enforces expiry (`401`), revocation (`401`), and per-task token budgets (`403`).
   - `ci.rs` (78 LOC): Pure Sans-I/O `SpotCiDispatcher` targeting Cloud Batch Spot `e2-standard-4` (scale-to-0) with automatic superseding cancellation when a newer `CommitId` lands for an active `(repo, ChangeId)`.
   - `server.rs` (267 LOC) & `snapshot.rs` (142 LOC): Zero-trust `axum` IPv6 broker reading upstream LLM keys **exclusively** from `$CREDENTIALS_DIRECTORY` (`systemd LoadCredential=`), plus `/v1/snapshot`, `/v1/diff`, and `/v1/reconcile` endpoints directly feeding `crates/infra-ui --endpoint`.
2. **`crates/node-vcs` (Authoritative VCS + Packed Store, `e2-micro` + 20 GB SSD, `wg0: fd10:100::2`):**
   - `store.rs` (115 LOC) & `server.rs` (112 LOC): Content-addressed blob & bookmark ref store delegating `<= 8 KiB` blobs inline to SQLite WAL and `> 8 KiB` blobs to `crates/drive-store`, firing `(repo, ChangeId, CommitId)` push webhooks to `node-ctrl`.
3. **`crates/agent-harness` (Zero-Secret Sandbox Runner, `e2-micro` Always Free, `wg0: fd10:100::3`):**
   - `fsm.rs` (153 LOC): Pure Sans-I/O `AgentFsm` with deterministic step caps, token accounting, and trajectory logging.
   - `sandbox.rs` (103 LOC) & `runner.rs` (98 LOC): `/usr/bin/bwrap` isolation (`--unshare-all`, `--clearenv`, read-only `/usr`, isolated `/work`, zero network namespace, zero raw keys) routing LLM calls strictly through `node-ctrl` leases.

## How to Inspect & Verify

```bash
cargo test -p node-ctrl -p node-vcs -p agent-harness --offline --target-dir target
cargo clippy -p node-ctrl -p node-vcs -p agent-harness --all-targets --offline --target-dir target -- -D warnings
```
