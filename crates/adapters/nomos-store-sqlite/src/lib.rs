//! Crash-safe SQLite WAL adapter implementing [`LeaseStore`] and [`OffloadLedger`].
//!
//! Enforces `PRAGMA journal_mode = WAL`, `PRAGMA synchronous = FULL`,
//! `PRAGMA busy_timeout = 5000`, `PRAGMA foreign_keys = ON`, `STRICT` v2 tables,
//! `BEGIN IMMEDIATE` write transactions, and `0700`/`0600` permissions outside
//! `/tmp` (with an explicit test constructor for temporary directories).

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use nomos_core::lease::Lease;
use nomos_core::offload::budget::{BudgetSnapshot, DEFAULT_FIXED_OVERHEAD};
use nomos_core::offload::fsm::{Event, State};
use nomos_core::resource::Digest;
use nomos_core::time::ClockStamp;
use nomos_store::{LeaseStore, OffloadLedger, OffloadTransition, StoreError};
use rusqlite::{Connection, TransactionBehavior, params};

/// Current SQLite schema version managed by [`SqliteStore::migrate`].
pub const SCHEMA_VERSION: i64 = 2;

const MIGRATION_SQL: &str = "
CREATE TABLE IF NOT EXISTS monthly_overhead (
    month TEXT PRIMARY KEY,
    fixed_overhead_uusd INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS launches (
    job_id TEXT PRIMARY KEY,
    month TEXT NOT NULL,
    day TEXT NOT NULL,
    state TEXT NOT NULL,
    retries INTEGER NOT NULL,
    zone_index INTEGER NOT NULL,
    spent_micro_usd INTEGER NOT NULL,
    reserved_micro_usd INTEGER NOT NULL,
    updated_boot_id_hash BLOB NOT NULL,
    updated_boottime_ns INTEGER NOT NULL,
    updated_wall_epoch_secs INTEGER NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS idx_launches_month ON launches(month);
CREATE INDEX IF NOT EXISTS idx_launches_day ON launches(day);
CREATE INDEX IF NOT EXISTS idx_launches_state ON launches(state);

CREATE TABLE IF NOT EXISTS fsm_events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES launches(job_id) ON DELETE CASCADE,
    event TEXT NOT NULL,
    to_state TEXT NOT NULL,
    retries INTEGER NOT NULL,
    boot_id_hash BLOB NOT NULL,
    boottime_ns INTEGER NOT NULL,
    wall_epoch_secs INTEGER NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS idx_fsm_events_job ON fsm_events(job_id);

CREATE TABLE IF NOT EXISTS active_leases (
    id TEXT PRIMARY KEY,
    owner TEXT NOT NULL,
    generation INTEGER NOT NULL,
    boot_id_hash BLOB NOT NULL,
    expires_boottime_ns INTEGER NOT NULL,
    expires_wall_epoch_secs INTEGER NOT NULL,
    reserved_micro_usd INTEGER NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS idx_active_leases_expiry
    ON active_leases(expires_boottime_ns, expires_wall_epoch_secs);

CREATE TABLE IF NOT EXISTS fabric_receipts (
    receipt_id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES launches(job_id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    digest BLOB NOT NULL,
    recorded_wall_epoch_secs INTEGER NOT NULL
) STRICT;
";

/// Crash-safe SQLite WAL store for [`LeaseStore`] and [`OffloadLedger`].
#[derive(Debug)]
pub struct SqliteStore {
    conn: Connection,
    path: PathBuf,
}

impl SqliteStore {
    /// Opens or creates a production SQLite store at `db_path`.
    ///
    /// Rejects `/tmp` paths, creates missing parent directories with `0700`
    /// permissions, and sets `0600` permissions on the database file.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    pub fn open(db_path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = db_path.as_ref();
        if is_tmp_path(path) {
            return Err(StoreError::InvalidData(format!(
                "refusing production SQLite store in /tmp: `{}`",
                path.display()
            )));
        }
        Self::open_internal(path)
    }

    /// Opens or creates a SQLite store for tests, permitting temporary directories
    /// while still enforcing `0700`/`0600` permissions and full durability pragmas.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    pub fn open_for_test(db_path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open_internal(db_path.as_ref())
    }

    fn open_internal(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| {
                StoreError::Backend(format!("create sqlite dir `{}`: {e}", parent.display()))
            })?;
            fs::set_permissions(parent, Permissions::from_mode(0o700)).map_err(|e| {
                StoreError::Backend(format!("chmod 0700 sqlite dir `{}`: {e}", parent.display()))
            })?;
        }

        let conn = Connection::open(path).map_err(map_sqlite_err)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;",
        )
        .map_err(map_sqlite_err)?;

        if path.exists() {
            fs::set_permissions(path, Permissions::from_mode(0o600)).map_err(|e| {
                StoreError::Backend(format!("chmod 0600 sqlite db `{}`: {e}", path.display()))
            })?;
        }

        let mut store = Self {
            conn,
            path: path.to_path_buf(),
        };
        store.migrate()?;
        Ok(store)
    }

    /// Returns the filesystem path of the SQLite database.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Exposes the underlying `rusqlite::Connection` for crate-local diagnostics.
    #[must_use]
    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

impl LeaseStore for SqliteStore {
    /// Acquires `lease` inside a `BEGIN IMMEDIATE` transaction.
    ///
    /// Complexity: $O(\log N)$ time for primary-key lookup/insert over $N$ active leases, $O(1)$ auxiliary space.
    fn acquire(&mut self, lease: &Lease, now: ClockStamp) -> Result<(), StoreError> {
        if lease.is_stale(now) {
            return Err(StoreError::InvalidData(format!(
                "cannot acquire already-stale lease `{}`",
                lease.id
            )));
        }

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_sqlite_err)?;

        // Prune stale leases for this ID or expired on the current boot/wall clock.
        tx.execute(
            "DELETE FROM active_leases
             WHERE id = ?1 AND (boot_id_hash != ?2 OR expires_boottime_ns <= ?3 OR expires_wall_epoch_secs <= ?4)",
            params![
                lease.id,
                now.boot_id_hash.as_bytes().as_slice(),
                u64_to_i64(now.boottime_ns)?,
                u64_to_i64(now.wall_epoch_secs)?,
            ],
        )
        .map_err(map_sqlite_err)?;

        let inserted = tx
            .execute(
                "INSERT OR IGNORE INTO active_leases (
                    id, owner, generation, boot_id_hash,
                    expires_boottime_ns, expires_wall_epoch_secs, reserved_micro_usd
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    lease.id,
                    lease.owner,
                    u64_to_i64(lease.generation)?,
                    lease.expires.boot_id_hash.as_bytes().as_slice(),
                    u64_to_i64(lease.expires.boottime_ns)?,
                    u64_to_i64(lease.expires.wall_epoch_secs)?,
                    u64_to_i64(lease.reserved_micro_usd)?,
                ],
            )
            .map_err(map_sqlite_err)?;

        if inserted == 0 {
            return Err(StoreError::Conflict(format!(
                "lease `{}` is already active",
                lease.id
            )));
        }

        tx.commit().map_err(map_sqlite_err)?;
        Ok(())
    }

    /// Releases `id` inside a `BEGIN IMMEDIATE` transaction.
    ///
    /// Complexity: $O(\log N)$ time, $O(1)$ auxiliary space.
    fn release(&mut self, id: &str) -> Result<bool, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_sqlite_err)?;
        let changed = tx
            .execute("DELETE FROM active_leases WHERE id = ?1", params![id])
            .map_err(map_sqlite_err)?;
        tx.commit().map_err(map_sqlite_err)?;
        Ok(changed > 0)
    }

    /// Counts active, non-stale leases at `now` using `SELECT COUNT(*)`.
    ///
    /// Complexity: $O(N)$ time in SQLite scan, $O(1)$ auxiliary space.
    fn count_active(&self, now: ClockStamp) -> Result<usize, StoreError> {
        let count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM active_leases
                 WHERE boot_id_hash = ?1
                   AND expires_boottime_ns > ?2
                   AND expires_wall_epoch_secs > ?3",
                params![
                    now.boot_id_hash.as_bytes().as_slice(),
                    u64_to_i64(now.boottime_ns)?,
                    u64_to_i64(now.wall_epoch_secs)?,
                ],
                |row| row.get(0),
            )
            .map_err(map_sqlite_err)?;
        usize::try_from(count)
            .map_err(|_| StoreError::InvalidData(format!("negative lease count: {count}")))
    }

    /// Lists all active, non-stale leases at `now`.
    ///
    /// Complexity: $O(N)$ time, $O(N)$ auxiliary space for $N$ active leases.
    fn list_active(&self, now: ClockStamp) -> Result<Vec<Lease>, StoreError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, owner, generation, boot_id_hash,
                        expires_boottime_ns, expires_wall_epoch_secs, reserved_micro_usd
                 FROM active_leases
                 WHERE boot_id_hash = ?1
                   AND expires_boottime_ns > ?2
                   AND expires_wall_epoch_secs > ?3
                 ORDER BY id ASC",
            )
            .map_err(map_sqlite_err)?;

        let rows = stmt
            .query_map(
                params![
                    now.boot_id_hash.as_bytes().as_slice(),
                    u64_to_i64(now.boottime_ns)?,
                    u64_to_i64(now.wall_epoch_secs)?,
                ],
                |row| {
                    let id: String = row.get(0)?;
                    let owner: String = row.get(1)?;
                    let generation: i64 = row.get(2)?;
                    let boot_bytes: Vec<u8> = row.get(3)?;
                    let boottime_ns: i64 = row.get(4)?;
                    let wall_epoch_secs: i64 = row.get(5)?;
                    let reserved_micro_usd: i64 = row.get(6)?;
                    Ok((
                        id,
                        owner,
                        generation,
                        boot_bytes,
                        boottime_ns,
                        wall_epoch_secs,
                        reserved_micro_usd,
                    ))
                },
            )
            .map_err(map_sqlite_err)?;

        let mut out = Vec::new();
        for row in rows {
            let (
                id,
                owner,
                generation,
                boot_bytes,
                boottime_ns,
                wall_epoch_secs,
                reserved_micro_usd,
            ) = row.map_err(map_sqlite_err)?;
            let digest_bytes: [u8; 32] = boot_bytes.try_into().map_err(|_| {
                StoreError::InvalidData("invalid boot_id_hash length in active_leases".to_owned())
            })?;
            out.push(Lease {
                id,
                owner,
                generation: i64_to_u64(generation, "generation")?,
                expires: ClockStamp {
                    boot_id_hash: Digest::from_bytes(digest_bytes),
                    boottime_ns: i64_to_u64(boottime_ns, "expires_boottime_ns")?,
                    wall_epoch_secs: i64_to_u64(wall_epoch_secs, "expires_wall_epoch_secs")?,
                },
                reserved_micro_usd: i64_to_u64(reserved_micro_usd, "reserved_micro_usd")?,
            });
        }
        Ok(out)
    }
}

impl OffloadLedger for SqliteStore {
    /// Applies idempotent `STRICT` v2 schema migrations inside `BEGIN IMMEDIATE`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    fn migrate(&mut self) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_sqlite_err)?;
        tx.execute_batch(MIGRATION_SQL).map_err(map_sqlite_err)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(map_sqlite_err)?;
        tx.commit().map_err(map_sqlite_err)?;
        Ok(())
    }

    /// Reads the micro-USD [`BudgetSnapshot`] for `month` and `day`.
    ///
    /// Complexity: $O(M)$ time in launches for the month/day, $O(1)$ auxiliary space.
    fn read_budget_snapshot(&self, month: &str, day: &str) -> Result<BudgetSnapshot, StoreError> {
        let fixed_overhead_i64: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(
                    (SELECT fixed_overhead_uusd FROM monthly_overhead WHERE month = ?1),
                    ?2
                 )",
                params![month, u64_to_i64(DEFAULT_FIXED_OVERHEAD)?],
                |row| row.get(0),
            )
            .map_err(map_sqlite_err)?;

        let (month_spent, month_reserved): (i64, i64) = self
            .conn
            .query_row(
                "SELECT COALESCE(SUM(spent_micro_usd), 0), COALESCE(SUM(reserved_micro_usd), 0)
                 FROM launches WHERE month = ?1",
                params![month],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(map_sqlite_err)?;

        let (today_spent, today_reserved): (i64, i64) = self
            .conn
            .query_row(
                "SELECT COALESCE(SUM(spent_micro_usd), 0), COALESCE(SUM(reserved_micro_usd), 0)
                 FROM launches WHERE day = ?1",
                params![day],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(map_sqlite_err)?;

        let suspect_unreaped_count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM launches WHERE state = 'SuspectUnreaped'",
                [],
                |row| row.get(0),
            )
            .map_err(map_sqlite_err)?;

        let active_lease_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM active_leases", [], |row| row.get(0))
            .map_err(map_sqlite_err)?;

        Ok(BudgetSnapshot {
            fixed_overhead_uusd: i64_to_u64(fixed_overhead_i64, "fixed_overhead_uusd")?,
            month_spot_spent_uusd: i64_to_u64(month_spent, "month_spot_spent_uusd")?,
            month_reserved_uusd: i64_to_u64(month_reserved, "month_reserved_uusd")?,
            today_spent_uusd: i64_to_u64(today_spent, "today_spent_uusd")?,
            today_reserved_uusd: i64_to_u64(today_reserved, "today_reserved_uusd")?,
            suspect_unreaped_count: i64_to_u64(suspect_unreaped_count, "suspect_unreaped_count")?,
            active_lease_count: i64_to_u64(active_lease_count, "active_lease_count")?,
        })
    }

    /// Commits an offload transition atomically inside `BEGIN IMMEDIATE` before any RPC.
    ///
    /// Complexity: $O(\log N)$ time for indexed upserts and event append, $O(1)$ auxiliary space.
    fn commit_transition_atomically(
        &mut self,
        transition: &OffloadTransition,
    ) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_sqlite_err)?;

        let state_label = state_name(transition.next_state.state);
        let event_label = event_name(transition.event);

        tx.execute(
            "INSERT INTO launches (
                job_id, month, day, state, retries, zone_index,
                spent_micro_usd, reserved_micro_usd,
                updated_boot_id_hash, updated_boottime_ns, updated_wall_epoch_secs
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(job_id) DO UPDATE SET
                month = excluded.month,
                day = excluded.day,
                state = excluded.state,
                retries = excluded.retries,
                zone_index = excluded.zone_index,
                spent_micro_usd = excluded.spent_micro_usd,
                reserved_micro_usd = excluded.reserved_micro_usd,
                updated_boot_id_hash = excluded.updated_boot_id_hash,
                updated_boottime_ns = excluded.updated_boottime_ns,
                updated_wall_epoch_secs = excluded.updated_wall_epoch_secs",
            params![
                transition.job_id,
                transition.month,
                transition.day,
                state_label,
                i64::from(transition.next_state.retries),
                i64::from(transition.next_state.zone_index),
                u64_to_i64(transition.spent_micro_usd)?,
                u64_to_i64(transition.reserved_micro_usd)?,
                transition.recorded_at.boot_id_hash.as_bytes().as_slice(),
                u64_to_i64(transition.recorded_at.boottime_ns)?,
                u64_to_i64(transition.recorded_at.wall_epoch_secs)?,
            ],
        )
        .map_err(map_sqlite_err)?;

        tx.execute(
            "INSERT INTO fsm_events (
                job_id, event, to_state, retries, boot_id_hash, boottime_ns, wall_epoch_secs
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                transition.job_id,
                event_label,
                state_label,
                i64::from(transition.next_state.retries),
                transition.recorded_at.boot_id_hash.as_bytes().as_slice(),
                u64_to_i64(transition.recorded_at.boottime_ns)?,
                u64_to_i64(transition.recorded_at.wall_epoch_secs)?,
            ],
        )
        .map_err(map_sqlite_err)?;

        if let Some(lease) = &transition.lease {
            tx.execute(
                "INSERT INTO active_leases (
                    id, owner, generation, boot_id_hash,
                    expires_boottime_ns, expires_wall_epoch_secs, reserved_micro_usd
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET
                    owner = excluded.owner,
                    generation = excluded.generation,
                    boot_id_hash = excluded.boot_id_hash,
                    expires_boottime_ns = excluded.expires_boottime_ns,
                    expires_wall_epoch_secs = excluded.expires_wall_epoch_secs,
                    reserved_micro_usd = excluded.reserved_micro_usd",
                params![
                    lease.id,
                    lease.owner,
                    u64_to_i64(lease.generation)?,
                    lease.expires.boot_id_hash.as_bytes().as_slice(),
                    u64_to_i64(lease.expires.boottime_ns)?,
                    u64_to_i64(lease.expires.wall_epoch_secs)?,
                    u64_to_i64(lease.reserved_micro_usd)?,
                ],
            )
            .map_err(map_sqlite_err)?;
        }

        tx.commit().map_err(map_sqlite_err)?;
        Ok(())
    }
}

fn is_tmp_path(path: &Path) -> bool {
    if path.starts_with("/tmp") {
        return true;
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty())
        && let Ok(canon) = fs::canonicalize(parent)
        && canon.starts_with("/tmp")
    {
        return true;
    }
    false
}

fn u64_to_i64(value: u64) -> Result<i64, StoreError> {
    i64::try_from(value)
        .map_err(|_| StoreError::InvalidData(format!("u64 value {value} exceeds i64::MAX")))
}

fn i64_to_u64(value: i64, field: &str) -> Result<u64, StoreError> {
    u64::try_from(value)
        .map_err(|_| StoreError::InvalidData(format!("negative {field} in SQLite: {value}")))
}

fn map_sqlite_err(err: rusqlite::Error) -> StoreError {
    StoreError::Backend(err.to_string())
}

const fn state_name(state: State) -> &'static str {
    match state {
        State::Init => "Init",
        State::Admitted => "Admitted",
        State::Provisioning => "Provisioning",
        State::Running => "Running",
        State::DrainingCache => "DrainingCache",
        State::Teardown => "Teardown",
        State::SuspectUnreaped => "SuspectUnreaped",
        State::VerifiedReaped => "VerifiedReaped",
        State::Archived => "Archived",
    }
}

const fn event_name(event: Event) -> &'static str {
    match event {
        Event::BudgetAdmitted => "BudgetAdmitted",
        Event::CreateOk => "CreateOk",
        Event::CreateErrorOrTimeout => "CreateErrorOrTimeout",
        Event::SshReadyAndKeyLoaded => "SshReadyAndKeyLoaded",
        Event::ProvisionTimeoutOrError => "ProvisionTimeoutOrError",
        Event::JobExited => "JobExited",
        Event::WallTimeout => "WallTimeout",
        Event::PreemptedDeadOrUnreachable => "PreemptedDeadOrUnreachable",
        Event::DrainComplete => "DrainComplete",
        Event::DrainTimeoutOrLost => "DrainTimeoutOrLost",
        Event::TeardownVerifiedGone => "TeardownVerifiedGone",
        Event::ReapFailed => "ReapFailed",
        Event::ReapConfirmed => "ReapConfirmed",
        Event::LedgerReconciled => "LedgerReconciled",
        Event::LeaseExpired => "LeaseExpired",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_open_rejects_tmp_paths() {
        let err = SqliteStore::open("/tmp/nomos-test-should-fail.sqlite").unwrap_err();
        assert!(matches!(err, StoreError::InvalidData(_)));
    }
}
