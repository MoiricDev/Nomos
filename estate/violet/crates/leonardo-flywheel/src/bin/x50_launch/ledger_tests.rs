use super::ledger::{Arm, Checkpoint, Ledger, Reservation, Stage, now_epoch};
use super::storage::Archive;

fn reservation() -> Reservation {
    Reservation {
        session: "x50-test-1".into(),
        job_sha256: "a".repeat(64),
        arm: Arm::T1,
        stage: Stage::Pilot,
        ceiling: 1_200,
        step_limit: 20,
        step_floor: 0,
        run_manifest_sha256: "b".repeat(64),
        balance_before: 10_000,
        reconcile_after_epoch: now_epoch().unwrap() + 200,
        final_slice: true,
    }
}

#[test]
fn reserves_and_atomically_settles_one_session() {
    let mut ledger = Ledger::default();
    let run = reservation();
    ledger
        .reserve(run.clone(), "protocol", "train", None)
        .unwrap();
    assert!(
        ledger
            .reserve(run.clone(), "protocol", "train", None)
            .is_err()
    );
    // Prepaid or foreign balance increases require reconciliation, not negative costs.
    assert!(ledger.settle(10_001, None, false).is_err());
    assert!(ledger.pending.is_some());
    let digest = "c".repeat(64);
    ledger
        .settle(
            9_300,
            Some(Checkpoint {
                sha256: digest.clone(),
                step: 20,
            }),
            false,
        )
        .unwrap();
    assert_eq!(ledger.portfolio_spend(Arm::T1, Stage::Pilot), 700);
    assert!(ledger.stage_closed(Arm::T1, Stage::Pilot));
    assert_eq!(
        ledger.latest_checkpoint(Arm::T1, Stage::Pilot),
        Some(digest.as_str())
    );
    assert_eq!(ledger.checkpoint_step(&digest), Some(20));
    assert!(ledger.check_budget(Arm::T1, Stage::Pilot, 100).is_err());
}

#[test]
fn reconciles_failure_against_the_original_allowance() {
    let mut ledger = Ledger::default();
    let mut run = reservation();
    run.ceiling = 500;
    ledger
        .reserve(run.clone(), "protocol", "train", None)
        .unwrap();
    ledger.settle(9_950, None, true).unwrap();
    assert_eq!(ledger.portfolio_spend(Arm::T1, Stage::Pilot), 500);

    let mut retry = run;
    retry.session = "x50-test-2".into();
    retry.job_sha256 = "d".repeat(64);
    retry.balance_before = 9_950;
    retry.ceiling = 701;
    assert!(
        ledger
            .reserve(retry.clone(), "protocol", "train", None)
            .is_err()
    );
    retry.ceiling = 700;
    assert!(
        ledger
            .reserve(retry.clone(), "protocol", "wrong-train", None)
            .is_err()
    );
    ledger.reserve(retry, "protocol", "train", None).unwrap();
    ledger.settle(9_240, None, true).unwrap();
    assert!(
        ledger.check_budget(Arm::T2, Stage::Pilot, 100).is_err(),
        "over-reservation charge stops the campaign"
    );
}

#[test]
fn continuation_budget_is_portfolio_shared_and_protects_shutdown() {
    let mut ledger = Ledger::default();
    let mut run = reservation();
    run.balance_before = 43_000;
    let mut ordinal = 0;
    for (stage, arm, amounts) in [
        (Stage::Pilot, Arm::T1, vec![1_200]),
        (Stage::Pilot, Arm::T2, vec![1_500]),
        (Stage::Full, Arm::T1, vec![4_000]),
        (Stage::Full, Arm::T2, vec![5_000]),
        (Stage::Extension, Arm::T1, vec![1_000; 7]),
        (Stage::Extension, Arm::T2, vec![800]),
    ] {
        for amount in amounts {
            ordinal += 1;
            run.session = format!("x50-case-{ordinal}");
            run.job_sha256 = format!("{ordinal:064x}");
            run.stage = stage;
            run.arm = arm;
            run.ceiling = amount;
            ledger
                .reserve(run.clone(), "protocol", "train", None)
                .unwrap();
            run.balance_before -= amount;
            ledger.settle(run.balance_before, None, false).unwrap();
        }
    }
    assert_eq!(ledger.portfolio_spend(Arm::T1, Stage::Extension), 7_800);
    assert_eq!(ledger.portfolio_spend(Arm::T2, Stage::Extension), 7_800);
    assert!(ledger.check_budget(Arm::T1, Stage::Extension, 1).is_err());
}

#[test]
fn archive_lock_survives_atomic_ledger_replacement() {
    let dir = std::env::temp_dir().join(format!("x50-test-archive-{}", std::process::id()));
    let first = Archive::open(&dir).unwrap();
    assert!(Archive::open(&dir).is_err());
    let mut ledger = first.read().unwrap();
    ledger
        .reserve(reservation(), "protocol", "train", None)
        .unwrap();
    first.write(&ledger).unwrap();
    let persisted = first.read().unwrap();
    assert_eq!(persisted.pending.unwrap().ceiling, 1_200);
    assert!(Archive::open(&dir).is_err());
    drop(first);
    assert!(Archive::open(&dir).is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn interrupted_progress_is_retained_without_closing_the_stage() {
    let mut ledger = Ledger::default();
    ledger
        .reserve(reservation(), "protocol", "train", None)
        .unwrap();
    let digest = "c".repeat(64);
    let checkpoint = Checkpoint {
        sha256: digest.clone(),
        step: 7,
    };
    ledger.settle(9_980, Some(checkpoint), true).unwrap();
    assert_eq!(
        ledger.latest_checkpoint(Arm::T1, Stage::Pilot),
        Some(digest.as_str())
    );
    assert_eq!(ledger.checkpoint_step(&digest), Some(7));
    assert!(!ledger.stage_closed(Arm::T1, Stage::Pilot));
}
