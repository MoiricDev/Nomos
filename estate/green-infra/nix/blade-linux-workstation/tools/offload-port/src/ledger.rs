//! SQLite ledger v2 adapter (`-cmd ".timeout 5000"`, `-readonly` for reads,
//! `BEGIN IMMEDIATE` for writes, live index parity, and append-only `fsm_events`).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::fsm::{BudgetSnapshot, Lease, State};
use crate::scope::is_valid_job_id;

pub fn default_ledger_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/kmosoti".to_string());
    PathBuf::from(home).join(".local/state/offload-port/ledger.sqlite3")
}

fn run_sql_inner(db: &Path, sql: &str, readonly: bool) -> Result<String, String> {
    let mut cmd = Command::new("sqlite3");
    cmd.args(["-batch", "-bail", "-cmd", ".timeout 5000"]);
    if readonly {
        cmd.arg("-readonly");
    }
    let mut child = cmd
        .arg(db)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn sqlite3: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(sql.as_bytes()).map_err(|e| format!("failed writing SQL to sqlite3: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("failed waiting on sqlite3: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "sqlite3 exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Idempotently creates v1 + v2 tables and live indexes inside `BEGIN IMMEDIATE`.
pub fn migrate_v2(db: &Path) -> Result<(), String> {
    if let Some(parent) = db.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating ledger parent dir: {e}"))?;
    }
    let sql = "
PRAGMA journal_mode = WAL;
BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS monthly_overhead (
  month_key TEXT PRIMARY KEY,
  stopped_disks_micro_usd INTEGER NOT NULL,
  gcs_cache_micro_usd INTEGER NOT NULL,
  total_overhead_micro_usd INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS launches (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  job_id TEXT NOT NULL UNIQUE,
  instance_name TEXT NOT NULL,
  profile TEXT NOT NULL,
  machine_type TEXT NOT NULL,
  zone TEXT NOT NULL,
  month_key TEXT NOT NULL,
  status TEXT NOT NULL,
  max_run_mins INTEGER NOT NULL,
  started_at_epoch INTEGER NOT NULL,
  ended_at_epoch INTEGER,
  estimated_worst_case_micro_usd INTEGER NOT NULL,
  actual_wall_secs INTEGER,
  reconciled_cost_micro_usd INTEGER,
  notes TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_launches_instance ON launches(instance_name);
CREATE INDEX IF NOT EXISTS idx_launches_month ON launches(month_key);
CREATE TABLE IF NOT EXISTS fsm_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  job_id TEXT NOT NULL,
  schema_version INTEGER NOT NULL,
  generation INTEGER NOT NULL,
  from_state TEXT NOT NULL,
  to_state TEXT NOT NULL,
  mono_ns INTEGER NOT NULL,
  wall_epoch INTEGER NOT NULL,
  gcp_op_id TEXT NOT NULL DEFAULT '',
  cost_micro_usd INTEGER NOT NULL DEFAULT 0,
  evidence_hash TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_fsm_events_job ON fsm_events(job_id);
CREATE TABLE IF NOT EXISTS active_leases (
  job_id TEXT PRIMARY KEY,
  owner_pid INTEGER NOT NULL,
  generation INTEGER NOT NULL,
  lease_expires_mono_ns INTEGER NOT NULL,
  reserved_micro_usd INTEGER NOT NULL,
  state TEXT NOT NULL
);
COMMIT;
";
    run_sql_inner(db, sql, false).map(|_| ())
}

fn validate_month_key(month_key: &str) -> Result<(), String> {
    let bytes = month_key.as_bytes();
    if bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
    {
        Ok(())
    } else {
        Err(format!("invalid month_key: {month_key}"))
    }
}

fn parse_u64_strict(s: &str, field: &str) -> Result<u64, String> {
    s.trim()
        .parse::<u64>()
        .map_err(|_| format!("corrupt ledger integer in {field}: {s:?}"))
}

/// Single-transaction, read-only, fail-closed budget snapshot (avoids double-counting active leases).
pub fn read_budget_snapshot(
    db: &Path,
    month_key: &str,
    day_start_epoch: i64,
) -> Result<BudgetSnapshot, String> {
    validate_month_key(month_key)?;
    if !db.is_file() {
        return Ok(BudgetSnapshot {
            fixed_overhead_micro_usd: 1_000_000,
            month_spot_spent_micro_usd: 0,
            month_reserved_micro_usd: 0,
            today_spent_micro_usd: 0,
            today_reserved_micro_usd: 0,
            suspect_unreaped_count: 0,
            active_lease_count: 0,
        });
    }

    let has_leases = run_sql_inner(
        db,
        "SELECT CASE WHEN EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='active_leases') THEN 1 ELSE 0 END;",
        true,
    )?
    .trim()
        == "1";

    let sql = if has_leases {
        format!(
            "BEGIN;
SELECT COALESCE((SELECT total_overhead_micro_usd FROM monthly_overhead WHERE month_key = '{month_key}'), 1000000);
SELECT COALESCE(SUM(COALESCE(reconciled_cost_micro_usd, estimated_worst_case_micro_usd)), 0)
  FROM launches WHERE month_key = '{month_key}' AND job_id NOT IN (SELECT job_id FROM active_leases);
SELECT COALESCE(SUM(COALESCE(reconciled_cost_micro_usd, estimated_worst_case_micro_usd)), 0)
  FROM launches WHERE month_key = '{month_key}' AND started_at_epoch >= {day_start_epoch}
  AND job_id NOT IN (SELECT job_id FROM active_leases);
SELECT COALESCE(SUM(reserved_micro_usd), 0) FROM active_leases;
SELECT COUNT(*) FROM active_leases WHERE state = 'SUSPECT_UNREAPED';
SELECT COUNT(*) FROM active_leases;
COMMIT;"
        )
    } else {
        format!(
            "BEGIN;
SELECT COALESCE((SELECT total_overhead_micro_usd FROM monthly_overhead WHERE month_key = '{month_key}'), 1000000);
SELECT COALESCE(SUM(COALESCE(reconciled_cost_micro_usd, estimated_worst_case_micro_usd)), 0)
  FROM launches WHERE month_key = '{month_key}';
SELECT COALESCE(SUM(COALESCE(reconciled_cost_micro_usd, estimated_worst_case_micro_usd)), 0)
  FROM launches WHERE month_key = '{month_key}' AND started_at_epoch >= {day_start_epoch};
SELECT 0; SELECT 0; SELECT 0;
COMMIT;"
        )
    };

    let out = run_sql_inner(db, &sql, true)?;
    let lines: Vec<&str> = out.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() != 6 {
        return Err(format!("expected 6 ledger lines, got {}: {out:?}", lines.len()));
    }
    let reserved = parse_u64_strict(lines[3], "month_reserved")?;
    Ok(BudgetSnapshot {
        fixed_overhead_micro_usd: parse_u64_strict(lines[0], "fixed_overhead")?,
        month_spot_spent_micro_usd: parse_u64_strict(lines[1], "month_spot_spent")?,
        today_spent_micro_usd: parse_u64_strict(lines[2], "today_spent")?,
        month_reserved_micro_usd: reserved,
        today_reserved_micro_usd: reserved,
        suspect_unreaped_count: parse_u64_strict(lines[4], "suspect_count")?,
        active_lease_count: parse_u64_strict(lines[5], "active_leases")?,
    })
}

/// Reads `(job_id, State, Lease)` rows fail-closed (errors on malformed rows, invalid job_id, or unknown state).
pub fn read_active_leases(db: &Path) -> Result<Vec<(String, State, Lease)>, String> {
    if !db.is_file() {
        return Ok(Vec::new());
    }
    let check = run_sql_inner(
        db,
        "SELECT CASE WHEN EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='active_leases') THEN 1 ELSE 0 END;",
        true,
    )?;
    if check.trim() != "1" {
        return Ok(Vec::new());
    }
    let out = run_sql_inner(
        db,
        "SELECT job_id, state, owner_pid, generation, lease_expires_mono_ns FROM active_leases;",
        true,
    )?;
    let mut leases = Vec::new();
    for line in out.lines().filter(|l| !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split('|').collect();
        if cols.len() != 5 {
            return Err(format!("corrupt active_leases row: {line:?}"));
        }
        let jid = cols[0].trim();
        if !is_valid_job_id(jid) {
            return Err(format!("invalid job_id in active_leases: {jid:?}"));
        }
        let raw_state = cols[1].trim();
        let state = State::parse(raw_state)
            .ok_or_else(|| format!("invalid state in active_leases: {raw_state:?}"))?;
        let owner_pid = cols[2].trim().parse::<u32>().map_err(|_| format!("bad pid: {line:?}"))?;
        let generation = parse_u64_strict(cols[3], "generation")?;
        let lease_expires_mono_ns = parse_u64_strict(cols[4], "lease_expires_mono_ns")?;
        leases.push((jid.to_string(), state, Lease { owner_pid, generation, lease_expires_mono_ns }));
    }
    Ok(leases)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsm::SCHEMA_VERSION;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDb(PathBuf);
    impl TempDb {
        fn new() -> Self {
            let id = SEQ.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "offload-ledger-test-{}-{id}.sqlite3",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&p);
            Self(p)
        }
    }
    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
            let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
        }
    }

    #[test]
    fn migrates_reads_snapshot_and_avoids_double_counting() {
        let tmp = TempDb::new();
        migrate_v2(&tmp.0).expect("first migrate_v2");
        migrate_v2(&tmp.0).expect("idempotent second migrate_v2");

        run_sql_inner(
            &tmp.0,
            &format!(
                "BEGIN IMMEDIATE;
                 INSERT INTO monthly_overhead VALUES ('2026-12', 0, 1000000, 1000000);
                 INSERT INTO launches(job_id, instance_name, profile, machine_type, zone, month_key, status, max_run_mins, started_at_epoch, estimated_worst_case_micro_usd, reconciled_cost_micro_usd)
                   VALUES ('done-1', 'offload-done-1', 'build-cuda', 'c3-highcpu-22', 'us-central1-a', '2026-12', 'completed', 60, 100, 360000, 48000);
                 INSERT INTO launches(job_id, instance_name, profile, machine_type, zone, month_key, status, max_run_mins, started_at_epoch, estimated_worst_case_micro_usd, reconciled_cost_micro_usd)
                   VALUES ('live-1', 'offload-live-1', 'build-cuda', 'c3-highcpu-22', 'us-central1-a', '2026-12', 'running', 60, 200, 360000, NULL);
                 INSERT INTO active_leases VALUES ('live-1', 999, 1, 5000, 360000, 'RUNNING');
                 INSERT INTO fsm_events(job_id, schema_version, generation, from_state, to_state, mono_ns, wall_epoch)
                   VALUES ('live-1', {SCHEMA_VERSION}, 1, 'INIT', 'ADMITTED', 1000, 200);
                 COMMIT;"
            ),
            false,
        )
        .expect("seed rows");

        let snap = read_budget_snapshot(&tmp.0, "2026-12", 50).expect("read snapshot");
        assert_eq!(snap.fixed_overhead_micro_usd, 1_000_000);
        assert_eq!(snap.month_spot_spent_micro_usd, 48_000); // live-1 excluded from launches sum
        assert_eq!(snap.month_reserved_micro_usd, 360_000);
        assert_eq!(snap.active_lease_count, 1);

        let leases = read_active_leases(&tmp.0).expect("read active leases");
        assert_eq!(leases.len(), 1);
        assert_eq!(leases[0].0, "live-1");
        assert_eq!(leases[0].1, State::Running);
        assert_eq!(leases[0].2.generation, 1);

        run_sql_inner(&tmp.0, "UPDATE active_leases SET state='running' WHERE job_id='live-1';", false).unwrap();
        assert!(read_active_leases(&tmp.0).is_err());
    }
}
