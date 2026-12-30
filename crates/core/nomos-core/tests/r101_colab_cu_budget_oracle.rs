//! Room-1 frozen oracle for `ColabCuBudgetPolicy` and `admit_colab_cu_lease` (`nomos-core::offload::budget`):
//! - `N_max = 1` active runtime slot rejection (`COLAB_CU_MAX_ACTIVE_SLOTS == 1`).
//! - `50_000` milliccu (`50.000 CU`) reserve floor enforcement.
//! - `1_000_000` milliccu (`1,000.000 CU`) cumulative program cap enforcement.
//! - Fail-closed `SuspectUnreaped` precedence and `u128` overflow resilience.

use nomos_core::offload::budget::{
    COLAB_CU_MAX_ACTIVE_SLOTS, COLAB_CU_PROGRAM_CAP_MILLICCU, COLAB_CU_RESERVE_FLOOR_MILLICCU,
    ColabCuAdmissionDecision, ColabCuBudgetPolicy, ColabCuLedgerSnapshot, ColabCuRejectReason,
    admit_colab_cu_lease, worst_case_colab_milliccu,
};

fn healthy_snapshot() -> ColabCuLedgerSnapshot {
    ColabCuLedgerSnapshot {
        available_balance_milliccu: 250_000,
        program_spent_milliccu: 120_000,
        reserved_milliccu: 0,
        active_slots: 0,
        suspect_unreaped_count: 0,
    }
}

#[test]
fn colab_cu_policy_locks_canonical_constants_and_ceiling_burn_reservation() {
    let policy = ColabCuBudgetPolicy::new();
    assert_eq!(COLAB_CU_MAX_ACTIVE_SLOTS, 1);
    assert_eq!(COLAB_CU_RESERVE_FLOOR_MILLICCU, 50_000);
    assert_eq!(COLAB_CU_PROGRAM_CAP_MILLICCU, 1_000_000);
    assert_eq!(policy, ColabCuBudgetPolicy::default());
    assert_eq!(policy.max_active_slots, 1);
    assert_eq!(policy.reserve_floor_milliccu, 50_000);
    assert_eq!(policy.program_cap_milliccu, 1_000_000);

    // Ceiling integer reservation: 13_080 milliccu/hr (~A100) for 30 min = 6_540 milliccu;
    // 1_960 milliccu/hr (~T4) for 1 min = ceil(1960 / 60) = 33 milliccu.
    assert_eq!(worst_case_colab_milliccu(13_080, 30), 6_540);
    assert_eq!(worst_case_colab_milliccu(1_960, 1), 33);
}

#[test]
fn colab_cu_fails_closed_on_suspect_unreaped_before_any_headroom_check() {
    let policy = ColabCuBudgetPolicy::new();
    let mut snap = healthy_snapshot();
    snap.suspect_unreaped_count = 1;
    snap.active_slots = 5;

    assert_eq!(
        admit_colab_cu_lease(&policy, &snap, 1_000),
        ColabCuAdmissionDecision::Reject(ColabCuRejectReason::SuspectUnreaped)
    );
    assert_eq!(
        ColabCuRejectReason::SuspectUnreaped.as_str(),
        "fail-closed: unresolved SuspectUnreaped Colab runtime exists"
    );
}

#[test]
fn colab_cu_enforces_n_max_one_active_slot_and_rejects_zero_reservation() {
    let policy = ColabCuBudgetPolicy::new();
    let mut snap = healthy_snapshot();

    assert_eq!(
        admit_colab_cu_lease(&policy, &snap, 0),
        ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ZeroReservation)
    );

    snap.active_slots = 1;
    assert_eq!(
        admit_colab_cu_lease(&policy, &snap, 5_000),
        ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ActiveSlotLimitReached {
            active_slots: 1,
            max_active_slots: 1,
        })
    );
}

#[test]
fn colab_cu_enforces_50k_milliccu_reserve_floor_and_1m_milliccu_program_cap() {
    let policy = ColabCuBudgetPolicy::new();

    // 1. Reserve floor boundary (`50_000` milliccu):
    // available = 90_000, reserved = 10_000 -> max spendable = 30_000.
    let floor_snap = ColabCuLedgerSnapshot {
        available_balance_milliccu: 90_000,
        program_spent_milliccu: 100_000,
        reserved_milliccu: 10_000,
        active_slots: 0,
        suspect_unreaped_count: 0,
    };
    assert_eq!(
        admit_colab_cu_lease(&policy, &floor_snap, 30_000),
        ColabCuAdmissionDecision::Admit {
            reserved_milliccu: 30_000,
            remaining_above_floor_milliccu: 0,
            remaining_program_headroom_milliccu: 860_000,
        }
    );
    assert_eq!(
        admit_colab_cu_lease(&policy, &floor_snap, 30_001),
        ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ReserveFloorBreached {
            projected_balance_milliccu: 49_999,
            reserve_floor_milliccu: 50_000,
        })
    );

    // 2. Program cap boundary (`1_000_000` milliccu):
    // program_spent = 970_000, reserved = 5_000 -> max remaining program budget = 25_000.
    let cap_snap = ColabCuLedgerSnapshot {
        available_balance_milliccu: 500_000,
        program_spent_milliccu: 970_000,
        reserved_milliccu: 5_000,
        active_slots: 0,
        suspect_unreaped_count: 0,
    };
    assert_eq!(
        admit_colab_cu_lease(&policy, &cap_snap, 25_000),
        ColabCuAdmissionDecision::Admit {
            reserved_milliccu: 25_000,
            remaining_above_floor_milliccu: 420_000,
            remaining_program_headroom_milliccu: 0,
        }
    );
    assert_eq!(
        admit_colab_cu_lease(&policy, &cap_snap, 25_001),
        ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ProgramCapExceeded {
            projected_program_milliccu: 1_000_001,
            program_cap_milliccu: 1_000_000,
        })
    );

    // 3. Extreme u64 overflow safety (`u64::MAX` request never wraps into false admission).
    let overflow_snap = ColabCuLedgerSnapshot {
        available_balance_milliccu: u64::MAX,
        program_spent_milliccu: 900_000,
        reserved_milliccu: 0,
        active_slots: 0,
        suspect_unreaped_count: 0,
    };
    assert_eq!(
        admit_colab_cu_lease(&policy, &overflow_snap, u64::MAX),
        ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ReserveFloorBreached {
            projected_balance_milliccu: 0,
            reserve_floor_milliccu: 50_000,
        })
    );
}

#[test]
fn colab_cu_saturates_u64_max_boundaries_in_burn_rate_and_program_cap() {
    // Exact u64::MAX ceiling boundary (`ceil_div == u64::MAX - 1`, `== u64::MAX`, and `> u64::MAX`).
    assert_eq!(worst_case_colab_milliccu(1, 1), 1);
    assert_eq!(worst_case_colab_milliccu(0, 60), 0);
    assert_eq!(worst_case_colab_milliccu(u64::MAX - 1, 60), u64::MAX - 1);
    assert_eq!(worst_case_colab_milliccu(u64::MAX, 60), u64::MAX);
    assert_eq!(worst_case_colab_milliccu(u64::MAX, 61), u64::MAX);
    assert_eq!(worst_case_colab_milliccu(u64::MAX, u32::MAX), u64::MAX);

    // Reach ProgramCapExceeded directly with `projected_program > u64::MAX` (zero reserve floor)
    // as well as `projected_program == u64::MAX`.
    let zero_floor_policy = ColabCuBudgetPolicy {
        max_active_slots: 1,
        reserve_floor_milliccu: 0,
        program_cap_milliccu: 1_000_000,
    };
    let snap = ColabCuLedgerSnapshot {
        available_balance_milliccu: u64::MAX,
        program_spent_milliccu: 900_000,
        reserved_milliccu: 0,
        active_slots: 0,
        suspect_unreaped_count: 0,
    };
    assert_eq!(
        admit_colab_cu_lease(&zero_floor_policy, &snap, u64::MAX - 900_000),
        ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ProgramCapExceeded {
            projected_program_milliccu: u64::MAX,
            program_cap_milliccu: 1_000_000,
        })
    );
    assert_eq!(
        admit_colab_cu_lease(&zero_floor_policy, &snap, u64::MAX),
        ColabCuAdmissionDecision::Reject(ColabCuRejectReason::ProgramCapExceeded {
            projected_program_milliccu: u64::MAX,
            program_cap_milliccu: 1_000_000,
        })
    );

    // Verify stable machine-readable rejection reason strings across all variants.
    assert_eq!(
        ColabCuRejectReason::ZeroReservation.as_str(),
        "colab reservation must be >= 1 milliccu"
    );
    assert_eq!(
        ColabCuRejectReason::ActiveSlotLimitReached {
            active_slots: 1,
            max_active_slots: 1,
        }
        .as_str(),
        "active Colab runtime slot limit reached"
    );
    assert_eq!(
        ColabCuRejectReason::ReserveFloorBreached {
            projected_balance_milliccu: 0,
            reserve_floor_milliccu: 50_000,
        }
        .as_str(),
        "breaches 50.000 CU reserve floor"
    );
    assert_eq!(
        ColabCuRejectReason::ProgramCapExceeded {
            projected_program_milliccu: 1_000_001,
            program_cap_milliccu: 1_000_000,
        }
        .as_str(),
        "exceeds 1000.000 CU cumulative program cap"
    );
}
