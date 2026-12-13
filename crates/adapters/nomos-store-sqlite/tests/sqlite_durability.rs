//! Integration tests for `nomos-store-sqlite` durability, `STRICT` schema
//! enforcement, atomic transitions, `count_active`, and `BEGIN IMMEDIATE`
//! multi-writer concurrency.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use nomos_core::lease::Lease;
use nomos_core::offload::fsm::{Event, OffloadState, State};
use nomos_core::resource::Digest;
use nomos_core::time::ClockStamp;
use nomos_store::{LeaseStore, OffloadLedger, OffloadTransition};
use nomos_store_sqlite::SqliteStore;

static COUNTER: AtomicU64 = AtomicU64::new(1);

fn temp_db_path(label: &str) -> (PathBuf, PathBuf) {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "nomos-sqlite-durability-{}-{}-{n}",
        std::process::id(),
        label
    ));
    let db = dir.join("ledger.sqlite");
    (dir, db)
}

fn stamp(boot: u8, boottime_ns: u64, wall_epoch_secs: u64) -> ClockStamp {
    ClockStamp {
        boot_id_hash: Digest::from_bytes([boot; 32]),
        boottime_ns,
        wall_epoch_secs,
    }
}

#[test]
fn pragmas_permissions_and_strict_schema_enforced() {
    let (dir, db) = temp_db_path("pragmas");
    let store = SqliteStore::open_for_test(&db).expect("open_for_test");

    let dir_mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    let db_mode = fs::metadata(&db).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700);
    assert_eq!(db_mode, 0o600);

    let sync: i64 = store
        .connection()
        .query_row("PRAGMA synchronous;", [], |r| r.get(0))
        .unwrap();
    let fk: i64 = store
        .connection()
        .query_row("PRAGMA foreign_keys;", [], |r| r.get(0))
        .unwrap();
    let journal: String = store
        .connection()
        .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sync, 2, "PRAGMA synchronous must be FULL (2)");
    assert_eq!(fk, 1, "PRAGMA foreign_keys must be ON (1)");
    assert_eq!(journal.to_lowercase(), "wal");

    // STRICT table must reject non-integer reserved_micro_usd.
    let strict_err = store.connection().execute(
        "INSERT INTO active_leases (
            id, owner, generation, boot_id_hash,
            expires_boottime_ns, expires_wall_epoch_secs, reserved_micro_usd
         ) VALUES ('bad', 'owner', 1, X'00', 10, 10, 'not-an-int')",
        [],
    );
    assert!(
        strict_err.is_err(),
        "STRICT table must reject TEXT in INTEGER column"
    );

    // Foreign-key constraint must reject orphan fsm_events.
    let fk_err = store.connection().execute(
        "INSERT INTO fsm_events (
            job_id, event, to_state, retries, boot_id_hash, boottime_ns, wall_epoch_secs
         ) VALUES ('missing-job', 'BudgetAdmitted', 'Admitted', 0, X'00', 1, 1)",
        [],
    );
    assert!(
        fk_err.is_err(),
        "foreign_keys=ON must reject orphan fsm_events"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn atomic_transition_and_count_active_work_end_to_end() {
    let (dir, db) = temp_db_path("atomic");
    let mut store = SqliteStore::open_for_test(&db).expect("open_for_test");

    let now = stamp(1, 100_000_000_000, 1_700_000_100);
    let expires = stamp(1, 200_000_000_000, 1_700_000_200);
    let lease = Lease {
        id: "lease-job-1".to_owned(),
        owner: "job-1".to_owned(),
        generation: 1,
        expires,
        reserved_micro_usd: 500_000,
    };

    let transition = OffloadTransition {
        job_id: "job-1".to_owned(),
        month: "2026-12".to_owned(),
        day: "2026-12-12".to_owned(),
        next_state: OffloadState {
            state: State::Admitted,
            retries: 0,
            zone_index: 0,
            lease: None,
        },
        event: Event::BudgetAdmitted,
        lease: Some(lease.clone()),
        spent_micro_usd: 0,
        reserved_micro_usd: 500_000,
        recorded_at: now,
    };

    store
        .commit_transition_atomically(&transition)
        .expect("commit_transition_atomically");

    assert_eq!(store.count_active(now).unwrap(), 1);
    assert_eq!(store.list_active(now).unwrap(), vec![lease]);

    let snap = store
        .read_budget_snapshot("2026-12", "2026-12-12")
        .expect("read_budget_snapshot");
    assert_eq!(snap.month_reserved_uusd, 500_000);
    assert_eq!(snap.today_reserved_uusd, 500_000);
    assert_eq!(snap.active_lease_count, 1);
    assert_eq!(snap.suspect_unreaped_count, 0);

    // Reboot invalidates count_active for the previous boot's lease.
    let rebooted = stamp(2, 1_000_000_000, 1_700_000_110);
    assert_eq!(store.count_active(rebooted).unwrap(), 0);

    assert!(store.release("lease-job-1").unwrap());
    assert_eq!(store.count_active(now).unwrap(), 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn four_concurrent_writers_begin_immediate_zero_sqlite_busy() {
    let (dir, db) = temp_db_path("concurrent");
    // Initialize schema once before spawning concurrent writers.
    let _init = SqliteStore::open_for_test(&db).expect("init store");
    drop(_init);

    let now = stamp(9, 10_000_000_000, 1_700_000_000);
    let expires = stamp(9, 900_000_000_000, 1_700_000_900);

    let mut handles = Vec::new();
    for worker_idx in 0..4u64 {
        let db_path = db.clone();
        handles.push(thread::spawn(move || {
            let mut store = SqliteStore::open_for_test(&db_path).expect("worker open");
            for iter in 0..25u64 {
                let job_id = format!("job-w{worker_idx}-i{iter}");
                let lease = Lease {
                    id: format!("lease-w{worker_idx}-i{iter}"),
                    owner: job_id.clone(),
                    generation: iter + 1,
                    expires,
                    reserved_micro_usd: 10_000,
                };
                let transition = OffloadTransition {
                    job_id,
                    month: "2026-12".to_owned(),
                    day: "2026-12-12".to_owned(),
                    next_state: OffloadState {
                        state: State::Admitted,
                        retries: 0,
                        zone_index: 0,
                        lease: None,
                    },
                    event: Event::BudgetAdmitted,
                    lease: Some(lease),
                    spent_micro_usd: 0,
                    reserved_micro_usd: 10_000,
                    recorded_at: now,
                };
                store
                    .commit_transition_atomically(&transition)
                    .expect("concurrent BEGIN IMMEDIATE commit must not fail with SQLITE_BUSY");
            }
        }));
    }

    for handle in handles {
        handle.join().expect("writer thread panicked");
    }

    let verifier = SqliteStore::open_for_test(&db).expect("verifier open");
    assert_eq!(verifier.count_active(now).unwrap(), 100);

    let _ = fs::remove_dir_all(&dir);
}
