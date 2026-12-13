# Note 02 — 4-Tier Sans-I/O Engine (`petgraph::StableDiGraph`), Group-Commit WAL & DST

- **Nodes:** Repo-wide control-plane engine (`green-core` + `green-infra` runtime shell) modeling `moiric` (`node-ctrl`, `node-vcs`, `node-agent-harness`, `node-ci-runner`, `drive.store`, `wg0`)
- **`jj` Change:** `mvvlkrsv` — `feat(engine): adopt 4-tier Sans-I/O petgraph core, group-commit tokio shell, and DST harness`
- **Key Files:**
  - [`crates/green-core/src/lib.rs`](../../crates/green-core/src/lib.rs) — Compiler-enforced `#![no_std]` + `#![forbid(unsafe_code)]` Functional Core
  - [`crates/green-core/src/engine.rs`](../../crates/green-core/src/engine.rs) — Tier 2 `ReconcilerCore` (`StableDiGraph`, fencing, Merkle-DAG, `Suspect` zombie recovery, `MonoTime`)
  - [`crates/green-core/src/topology.rs`](../../crates/green-core/src/topology.rs) — Pure-IPv6 `moiric` cluster DAG, security/cost invariant verifier, topological plan & DOT renderer
  - [`crates/green-core/tests/dst.rs`](../../crates/green-core/tests/dst.rs) — Tier 1 Deterministic Simulation & Verification Harness (`ChaCha20Rng` chaos scheduler)
  - [`src/shell/runtime.rs`](../../src/shell/runtime.rs) — Tier 3 Group-Commit Tokio loop (`tokio::select!`, `CancellationToken`, RPITIT `+ Send`)
  - [`src/shell/wal.rs`](../../src/shell/wal.rs) — Tier 4 Group-Commit JSONL WAL adapter (`sync_data()` once per batch + torn-tail crash recovery)
  - [`tests/runtime_group_commit.rs`](../../tests/runtime_group_commit.rs) — Tokio group-commit & cancellation integration tests

---

## Architecture & Distributed-Systems Edge Cases Solved

1. **Compiler-Enforced Sans-I/O (`#![no_std]` crate boundary):**
   - Moving the functional core into [`crates/green-core`](../../crates/green-core/Cargo.toml) with `#![no_std]` and `#![forbid(unsafe_code)]` makes it **impossible** for `tokio`, `std::fs`, `std::net`, `std::time::Instant::now()`, `SystemTime::now()`, or ambient `std::env::var` to sneak into core state transitions.
   - `petgraph::stable_graph::StableDiGraph` ensures `NodeIndex` handles stay valid across graph mutations.

2. **Generation Fencing (`O(1)` stale completion drop):**
   - Every state transition increments `ResourceNode.generation` (`Generation(u64)`).
   - Every async task and timer carries `Routed { node, generation, payload }`. Late completions from timed-out or cancelled tasks mismatch `node.generation` and are dropped in `O(1)` without mutating state.

3. **Merkle-DAG Causal Invalidation (Edge Case A — Phantom Dependencies):**
   - `OutputBinding` edges hash upstream `Converged` checksums into each child's `effective_spec_hash = BLAKE3(urn || base_spec_hash || sorted_output_parent_checksums)`.
   - When an upstream parent leaves `Converged` (`DriftDetected` or `apply_external_spec_change`), `causal_invalidate_dependents` immediately walks outgoing edges, bumps generations, transitions descendants to `Blocked`, and emits `DomainCommand::CancelInFlight` (cancelling the child's `CancellationToken` in Tier 3 before it binds stale outputs).

4. **Virtual Boot-Relative Clock `MonoTime` & WAL Recovery (Edge Case B):**
   - `std::time::Instant` is never stored in the WAL (it is meaningless across reboots) and `SystemTime` can jump backward on NTP skew.
   - `ReconcilerCore` uses monotonic `MonoTime(pub u64)` (milliseconds since `boot_epoch`) as an explicit parameter. WAL backoff entries persist `(boot_epoch, remaining_ms)`; `ReconcilerCore::recover_from_wal` reconstructs deadlines relative to the fresh boot's `MonoTime(0)`.

5. **Split-Brain Reconciliation & Zombie Adoption (Edge Case C):**
   - Timed-out mutating commands **never** jump straight to `Failed` or `Deleted`—they enter `ResourceState::Suspect` (and any uncompleted WAL `Intent` on crash recovery also recovers into `Suspect`).
   - Before any retry or create is permitted, `ReconcilerCore` emits read-only `DomainCommand::InspectByIdempotencyKey` (`BLAKE3(urn || effective_spec_hash || op || generation)`). If the cloud confirms existence (`InspectConfirmedExists`), the core adopts the zombie into `last_converged` / `Converged` without duplicating resources.

6. **Group-Commit WAL (`sync_data()` Before Side Effects):**
   - Tier 3's `run_runtime` drains all ready events via `rx.try_recv()`, steps `core.step_batch` once synchronously, and performs **one batched `wal.commit_batch` (`sync_data()`)** covering all mutating transitions in that tick *before* spawning any `tokio::spawn` provider tasks.
   - `JsonlFileWal::load_records` safely ignores an incomplete trailing line lacking a newline terminator from an interrupted crash write.

7. **Tier 1 Deterministic Simulation Testing (DST):**
   - [`crates/green-core/tests/dst.rs`](../../crates/green-core/tests/dst.rs) drives `ReconcilerCore` with `ChaCha20Rng::seed_from_u64` across 200 seeds on the 24-node `moiric` topology—injecting out-of-order network delays, transient 429s, zombie timeouts, mid-flight drift, and `SIGKILL` crashes both before and after WAL fsync—verifying invariants on every single step.

---

## Inspect & Verify

```bash
# Verify strict #![no_std] functional core
cargo check -p green-core --offline --target-dir target

# Run unit tests, 200-seed DST chaos suite, and Tokio group-commit integration tests
cargo test --workspace --offline --target-dir target

# Enforce zero warnings across all crates and test targets
cargo clippy --workspace --all-targets --offline --target-dir target -- -D warnings

# Inspect the Pure-IPv6 moiric DAG apply order & $20.94/mo cost summary
cargo run --offline --target-dir target -- plan
cargo run --offline --target-dir target -- plan --dot
```

---

## Learning Links

- **`petgraph::stable_graph::StableGraph` Docs:** https://docs.rs/petgraph/latest/petgraph/stable_graph/struct.StableGraph.html
- **BLAKE3 Specification & Rust Crate:** https://docs.rs/blake3/latest/blake3/
- **Tokio `select!`, Channels & `CancellationToken`:** https://tokio.rs/tokio/topics/shutdown
- **TigerBeetle / FoundationDB Deterministic Simulation Testing:** https://docs.tigerbeetle.com/concepts/safety/#simulation-testing
- **Sans-I/O Architecture Pattern:** https://sans-io.readthedocs.io/
