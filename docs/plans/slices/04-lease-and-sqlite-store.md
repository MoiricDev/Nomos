# Slice 04: Suspend-Safe Leases and SQLite Ledger Store

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/04-lease-and-sqlite-store`
- **Issue.** none

## Goal

Introduce suspend- and reboot-safe `nomos-core::lease::Lease`, define the `LeaseStore` and `OffloadLedger` ports on `nomos-store`, implement the crash-safe `nomos-store-sqlite` adapter (`WAL`, `synchronous = FULL`, `STRICT` v2 tables, `BEGIN IMMEDIATE`), and harden `nomos-loom` SQLite lease operations with `spawn_blocking` and `SELECT COUNT(*)`.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-core/src/lease.rs`, `crates/core/nomos-core/src/lib.rs` | Add `Lease` and `Lease::is_stale` delegating to `ClockStamp::is_expired_at` |
| Port | `crates/ports/nomos-store/src/lib.rs` | Add `serde`-free `LeaseStore` and `OffloadLedger` traits over `nomos-core` domain types |
| App | | Untouched |
| Adapter | `crates/adapters/nomos-store-sqlite/{Cargo.toml,src/lib.rs}` | Implement `LeaseStore` and `OffloadLedger` with `WAL`, `synchronous = FULL`, `foreign_keys = ON`, `busy_timeout = 5000`, `0700`/`0600` non-`/tmp` permissions, `STRICT` v2 tables, and `BEGIN IMMEDIATE` |
| Bin | `crates/bin/nomos-loom/src/{lease.rs,server.rs,quic_svc.rs}` | Upgrade Loom lease SQLite to `synchronous = FULL`, `BEGIN IMMEDIATE`, `count_active()`, and `tokio::task::spawn_blocking` |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Suspend-aware clock stamps | `crates/core/nomos-core/src/time.rs` | `ClockStamp` and `is_expired_at` for `Lease::is_stale` |
| Offload domain types | `crates/core/nomos-core/src/offload/` | `BudgetSnapshot`, `OffloadState`, `State`, `Event` for `OffloadLedger` |
| Store port crate | `crates/ports/nomos-store/src/lib.rs` | Host `LeaseStore` and `OffloadLedger` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Suspend-safe workload/offload `Lease` | `crates/core/nomos-core/src/lease.rs` | Duplicate `ClockStamp`-backed `Lease` structs in `ports/` or `adapters/` |
| SQLite ledger and lease store | `crates/adapters/nomos-store-sqlite/src/lib.rs` | Direct SQLite offload ledger queries outside `nomos-store-sqlite` |

## Oracle

- `crates/core/nomos-core/src/lease.rs` inline unit tests (staleness across boot identity change, `boottime_ns` expiry, and `wall_epoch_secs` expiry).
- `crates/adapters/nomos-store-sqlite/tests/sqlite_durability.rs` (verifier integration test for `PRAGMA synchronous = 2`, `PRAGMA foreign_keys = 1`, `STRICT` schema enforcement, atomic `commit_transition_atomically`, `count_active`, and 4-thread `BEGIN IMMEDIATE` concurrency with zero `SQLITE_BUSY`).
- `cargo xtask check-layers`, `cargo xtask check-core-purity`, and `cargo xtask check-trust-boundary`.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `Lease::is_stale` | $O(1)$ | $O(1)$ | No | Proof (delegates to `ClockStamp::is_expired_at`) |
| `SqliteStore::acquire` | $O(\log N)$ | $O(1)$ | No | Proof (`BEGIN IMMEDIATE` indexed primary-key insert) |
| `SqliteStore::release` | $O(\log N)$ | $O(1)$ | No | Proof (`BEGIN IMMEDIATE` primary-key delete) |
| `SqliteStore::count_active` | $O(N)$ | $O(1)$ | No | Proof (`SELECT COUNT(*)` without row materialization) |
| `SqliteStore::list_active` | $O(N)$ | $O(N)$ | No | Proof (scans `N` active rows) |
| `SqliteStore::commit_transition_atomically` | $O(\log N)$ | $O(1)$ | No | Proof (bounded `BEGIN IMMEDIATE` upsert and event append) |

## ADRs and Trust-Boundary Commits

- [ADR 0023](../../adr/0023-leases-and-sqlite-ledger.md) (`Trust-Boundary: specification`).
- Workspace registration, `layers.rs` package count update, and `sqlite_durability.rs` (`Trust-Boundary: verifier`).

## Deletes

- Replaces `list_active().len()` calls in `nomos-loom` status/telemetry paths with `count_active()`.

## Depends On

- Slice 03 (`stack/v0.3.0-alpha.1/03-clock-stamp-boottime`).
- Slice 08 (`stack/v0.3.0-alpha.1/08-offload-core-and-e1`).

## Unchecked

- Live hardware power-cut fsync durability beyond SQLite `PRAGMA synchronous = FULL` is not exercised in unit or integration tests.
