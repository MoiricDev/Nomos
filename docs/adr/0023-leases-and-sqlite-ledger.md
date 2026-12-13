# ADR 0023: Suspend-Safe Leases and SQLite Ledger Store

- **Status.** Accepted
- **Date.** 2026-12-12

## Context

Loom coordinates workload leases and cloud offload state across workstation suspend/resume cycles, reboots, and concurrent HTTP/QUIC handlers.
Wall-clock-only lease expirations fail across lid-closed suspend or NTP skew, while `PRAGMA synchronous = NORMAL` in SQLite WAL mode risks losing committed transactions on host power loss.
Furthermore, `rusqlite` versions before `0.41.1` (bundling SQLite below `3.54.1`) are affected by `RUSTSEC-2026-0459`.
A durable local ledger must commit every state transition and micro-USD budget reservation before any remote cloud RPC executes, enforce strict file permissions outside `/tmp`, and serialize writers cleanly under `BEGIN IMMEDIATE`.

## Decision

### 1. Suspend-Safe `nomos-core::lease::Lease`

`nomos-core::lease` defines `Lease` as a pure `#![no_std]` + `alloc` domain struct with `id: String`, `owner: String`, `generation: u64`, `expires: ClockStamp`, and `reserved_micro_usd: u64`.
`Lease::is_stale(&self, now: ClockStamp) -> bool` delegates directly to `self.expires.is_expired_at(now)`, returning `true` when `boot_id_hash` changes across a reboot, when `now.boottime_ns >= self.expires.boottime_ns`, or when `now.wall_epoch_secs >= self.expires.wall_epoch_secs`.

### 2. `LeaseStore` and `OffloadLedger` Ports on `nomos-store`

`crates/ports/nomos-store` defines two synchronous, `serde`-free driven ports over domain types from `nomos-core`:

- **`LeaseStore`.** Exposes `acquire`, `release`, `count_active`, and `list_active` using `nomos_core::lease::Lease` and `nomos_core::time::ClockStamp`.
- **`OffloadLedger`.** Exposes `migrate`, `read_budget_snapshot`, and `commit_transition_atomically` using `nomos_core::offload::{BudgetSnapshot, OffloadState}` and `nomos_core::lease::Lease`.

### 3. `nomos-store-sqlite` Adapter and Loom Hardening

`crates/adapters/nomos-store-sqlite` implements `LeaseStore` and `OffloadLedger` using `rusqlite >= 0.41.1` with bundled `SQLite >= 3.54.1` (fixing `RUSTSEC-2026-0459`):

- **Permissions.** Production constructors reject `/tmp` paths and enforce `0700` on the parent directory and `0600` on the SQLite database file; a dedicated test constructor permits temporary directories.
- **Connection Pragmas.** Every connection sets `PRAGMA journal_mode = WAL;`, `PRAGMA synchronous = FULL;`, `PRAGMA busy_timeout = 5000;`, and `PRAGMA foreign_keys = ON;`.
- **Schema (`STRICT` v2 Tables).** `migrate` creates `STRICT` tables `monthly_overhead`, `launches`, `fsm_events`, `active_leases`, and `fabric_receipts` with foreign-key constraints and indexes.
- **Atomic Commits Before RPC.** `commit_transition_atomically` executes inside `BEGIN IMMEDIATE` and commits to disk before any external RPC is dispatched; `count_active` executes `SELECT COUNT(*)` rather than materializing rows.
- **Loom Lease Broker.** `nomos-loom` upgrades its SQLite lease database to `synchronous = FULL`, `foreign_keys = ON`, `busy_timeout = 5000`, `BEGIN IMMEDIATE` write transactions, `SELECT COUNT(*)` via `count_active()`, and `tokio::task::spawn_blocking` around blocking SQLite calls in async handlers.

## Consequences

- Lease staleness and offload budget accounting remain pure and deterministic in `nomos-core`.
- `nomos-store` stays free of `serde` and SQLite types, preserving the hexagonal boundary.
- Crash recovery and concurrent writer contention are isolated behind `nomos-store-sqlite` and verified by integration tests.
