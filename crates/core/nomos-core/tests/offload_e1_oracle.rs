//! Experiment E1 (`$0` spend) verification oracle for `nomos-core::offload`.
//!
//! Covers:
//! - Exhaustive 9 x 15 = 135 `(State, Event)` FSM truth-table verification
//! - Deterministic `ZoneStockout` fallback (`us-central1-{a,b,c,f}`)
//! - Lid-closed `boottime_ns` suspend and `boot_id_hash` reboot lease staleness
//! - `proptest` fuzzing over budget admission, lifecycle events, hardware-to-disk
//!   compatibility, and 5-entry deny-list scope classification.

use nomos_core::offload::budget::{
    BudgetDecision, BudgetRejectReason, BudgetSnapshot, DAILY_CAP, DEFAULT_FIXED_OVERHEAD,
    HARD_CAP, SOFT_CAP, buffered_rate_uusd_per_sec, evaluate_admission, reserve_secs,
    worst_case_reservation_uusd,
};
use nomos_core::offload::fsm::{
    ClockReading, Event, FsmError, Lease, OffloadEffect, OffloadInput, OffloadState, State,
    TEARDOWN_MAX_RETRIES, ZONE_FALLBACK_ORDER, step_offload, transition,
};
use nomos_core::offload::profiles::{
    DiskType, ImageFamily, NetworkMode, PROFILES, SpecError, WorkerSpec, validate_worker_spec,
};
use nomos_core::offload::scope::{
    HARD_DENY_LIST, LEGACY_MANAGED_LABEL_VAL, MANAGED_LABEL_VAL, ResourceClass, classify_resource,
    classify_resource_with_deny_list,
};
use proptest::prelude::*;

fn expected_transition(state: State, event: Event, retries: u8) -> Option<(State, u8)> {
    use Event as E;
    use State as S;
    match (state, event) {
        (S::Init, E::BudgetAdmitted) => Some((S::Admitted, 0)),
        (S::Admitted, E::CreateOk) => Some((S::Provisioning, retries)),
        (S::Admitted, E::CreateErrorOrTimeout | E::LeaseExpired) => Some((S::Teardown, retries)),
        (S::Provisioning, E::SshReadyAndKeyLoaded) => Some((S::Running, retries)),
        (S::Provisioning, E::ProvisionTimeoutOrError | E::LeaseExpired) => {
            Some((S::Teardown, retries))
        }
        (S::Running, E::JobExited | E::WallTimeout) => Some((S::DrainingCache, retries)),
        (S::Running, E::PreemptedDeadOrUnreachable | E::LeaseExpired) => {
            Some((S::Teardown, retries))
        }
        (
            S::DrainingCache,
            E::DrainComplete
            | E::DrainTimeoutOrLost
            | E::PreemptedDeadOrUnreachable
            | E::LeaseExpired,
        ) => Some((S::Teardown, retries)),
        (S::Teardown, E::TeardownVerifiedGone) => Some((S::VerifiedReaped, retries)),
        (S::Teardown, E::ReapFailed) => {
            let next_retries = retries.saturating_add(1);
            if next_retries >= TEARDOWN_MAX_RETRIES {
                Some((S::SuspectUnreaped, next_retries))
            } else {
                Some((S::Teardown, next_retries))
            }
        }
        (S::SuspectUnreaped, E::ReapConfirmed) => Some((S::VerifiedReaped, retries)),
        (S::VerifiedReaped, E::LedgerReconciled) => Some((S::Archived, retries)),
        _ => None,
    }
}

#[test]
fn exhaustive_135_state_event_truth_table() {
    assert_eq!(State::ALL.len(), 9);
    assert_eq!(Event::ALL.len(), 15);

    let mut legal_count = 0usize;
    let mut illegal_count = 0usize;

    for &state in &State::ALL {
        for &event in &Event::ALL {
            for retries in [0u8, 1, 2, 3] {
                let actual = transition(state, event, retries);
                match expected_transition(state, event, retries) {
                    Some(expected) => {
                        assert_eq!(
                            actual,
                            Ok(expected),
                            "legal edge ({state:?}, {event:?}, retries={retries}) mismatch"
                        );
                        if retries == 0 {
                            legal_count += 1;
                        }
                    }
                    None => {
                        assert_eq!(
                            actual,
                            Err(FsmError { from: state, event }),
                            "illegal edge ({state:?}, {event:?}, retries={retries}) must fail"
                        );
                        if retries == 0 {
                            illegal_count += 1;
                        }
                    }
                }
            }
        }
    }

    assert_eq!(legal_count + illegal_count, 135);
    assert_eq!(legal_count, 19);
    assert_eq!(illegal_count, 116);
}

#[test]
fn zone_stockout_traverses_us_central1_a_b_c_f_then_teardown() {
    let now = ClockReading {
        boot_id_hash: 42,
        boottime_ns: 1_000,
        wall_epoch_secs: 1_700_000_000,
    };
    let lease = Lease {
        boot_id_hash: 42,
        expires_boottime_ns: 1_000_000_000,
        expires_wall_secs: 1_700_003_600,
    };
    let mut state = OffloadState::new(Some(lease));
    state = step_offload(
        &state,
        OffloadInput::Event {
            event: Event::BudgetAdmitted,
            now,
        },
    )
    .state;
    assert_eq!(state.state, State::Admitted);
    assert_eq!(state.zone(), ZONE_FALLBACK_ORDER[0]);

    for expected_zone in &ZONE_FALLBACK_ORDER[1..] {
        let decision = step_offload(&state, OffloadInput::ZoneStockout { now });
        assert_eq!(decision.state.state, State::Admitted);
        assert_eq!(decision.state.zone(), *expected_zone);
        assert_eq!(
            decision.effects,
            vec![
                OffloadEffect::PersistState,
                OffloadEffect::ProvisionInstance {
                    zone: expected_zone
                }
            ]
        );
        state = decision.state;
    }

    let exhausted = step_offload(&state, OffloadInput::ZoneStockout { now });
    assert_eq!(exhausted.state.state, State::Teardown);
    assert_eq!(
        exhausted.effects,
        vec![OffloadEffect::PersistState, OffloadEffect::TeardownInstance]
    );
}

#[test]
fn suspend_boottime_and_reboot_boot_id_expire_lease() {
    let lease = Lease {
        boot_id_hash: 0xABCD,
        expires_boottime_ns: 500_000_000_000,
        expires_wall_secs: 1_700_003_600,
    };
    let running = OffloadState {
        state: State::Running,
        retries: 0,
        zone_index: 0,
        lease: Some(lease),
    };

    // Lid-closed suspend: boot_id_hash unchanged, boottime_ns crossed expiry.
    let after_suspend = ClockReading {
        boot_id_hash: 0xABCD,
        boottime_ns: 500_000_000_000,
        wall_epoch_secs: 1_700_001_000,
    };
    let d1 = step_offload(&running, OffloadInput::Tick { now: after_suspend });
    assert_eq!(d1.state.state, State::Teardown);
    assert_eq!(
        d1.effects,
        vec![OffloadEffect::PersistState, OffloadEffect::TeardownInstance]
    );

    // Reboot: boot_id_hash changed even though boottime_ns is small.
    let after_reboot = ClockReading {
        boot_id_hash: 0xDEAD,
        boottime_ns: 10_000_000,
        wall_epoch_secs: 1_700_001_000,
    };
    let d2 = step_offload(&running, OffloadInput::Tick { now: after_reboot });
    assert_eq!(d2.state.state, State::Teardown);
    assert_eq!(
        d2.effects,
        vec![OffloadEffect::PersistState, OffloadEffect::TeardownInstance]
    );
}

#[test]
fn reservation_math_applies_jitter_floor_volatility_and_overflow_safety() {
    assert_eq!(reserve_secs(0), 60);
    assert_eq!(reserve_secs(1), 90);
    assert_eq!(buffered_rate_uusd_per_sec(100), 115);
    assert_eq!(buffered_rate_uusd_per_sec(1), 2);
    assert_eq!(worst_case_reservation_uusd(100, 1), 90 * 115);
    assert_eq!(buffered_rate_uusd_per_sec(u64::MAX), u64::MAX);
    assert_eq!(worst_case_reservation_uusd(u64::MAX, u32::MAX), u64::MAX);
}

#[test]
fn suspect_unreaped_and_cap_thresholds_fail_closed() {
    let mut snap = BudgetSnapshot {
        fixed_overhead_uusd: 9_000_000,
        month_spot_spent_uusd: 0,
        month_reserved_uusd: 0,
        today_spent_uusd: 0,
        today_reserved_uusd: 0,
        suspect_unreaped_count: 1,
        active_lease_count: 0,
    };
    assert_eq!(
        evaluate_admission(&snap, 10_000, 15),
        BudgetDecision::Reject(BudgetRejectReason::SuspectUnreaped)
    );
    snap.suspect_unreaped_count = 0;
    assert_eq!(
        evaluate_admission(&snap, DAILY_CAP + 1, 15),
        BudgetDecision::Reject(BudgetRejectReason::DailyCapExceeded)
    );
}

#[derive(Debug, Clone)]
enum FuzzOp {
    Launch {
        spot_uusd_per_sec: u64,
        mins: u32,
        day: u32,
    },
    CreateOk,
    SshReady,
    JobExit,
    DrainFinish,
    Preempt,
    Stockout,
    Suspend {
        delta_boottime_ns: u64,
    },
    Reboot {
        new_boot_id: u64,
    },
    TeardownVerify,
    TeardownFail,
    ReapConfirm,
    LedgerReconcile,
}

fn arb_fuzz_op() -> impl Strategy<Value = FuzzOp> {
    prop_oneof![
        (1u64..=300, 0u32..=180, 1u32..=31).prop_map(|(rate, mins, day)| FuzzOp::Launch {
            spot_uusd_per_sec: rate,
            mins,
            day,
        }),
        Just(FuzzOp::CreateOk),
        Just(FuzzOp::SshReady),
        Just(FuzzOp::JobExit),
        Just(FuzzOp::DrainFinish),
        Just(FuzzOp::Preempt),
        Just(FuzzOp::Stockout),
        (1u64..=1_000_000_000_000).prop_map(|d| FuzzOp::Suspend {
            delta_boottime_ns: d
        }),
        (1u64..=100).prop_map(|id| FuzzOp::Reboot { new_boot_id: id }),
        Just(FuzzOp::TeardownVerify),
        Just(FuzzOp::TeardownFail),
        Just(FuzzOp::ReapConfirm),
        Just(FuzzOp::LedgerReconcile),
    ]
}

proptest! {
    #[test]
    fn e1_budget_and_fsm_invariants_hold_under_fuzzing(
        ops in prop::collection::vec(arb_fuzz_op(), 1..64),
        initial_spent in 0u64..=20_000_000,
        initial_reserved in 0u64..=5_000_000,
        initial_today in 0u64..=DAILY_CAP,
        suspect_count in 0u64..=2,
    ) {
        let mut snap = BudgetSnapshot {
            fixed_overhead_uusd: DEFAULT_FIXED_OVERHEAD,
            month_spot_spent_uusd: initial_spent,
            month_reserved_uusd: initial_reserved,
            today_spent_uusd: initial_today,
            today_reserved_uusd: 0,
            suspect_unreaped_count: suspect_count,
            active_lease_count: 0,
        };

        let mut now = ClockReading {
            boot_id_hash: 1,
            boottime_ns: 1_000,
            wall_epoch_secs: 1_700_000_000,
        };
        let mut job = OffloadState::new(Some(Lease {
            boot_id_hash: 1,
            expires_boottime_ns: 500_000_000_000,
            expires_wall_secs: 1_700_003_600,
        }));

        for op in ops {
            match op {
                FuzzOp::Launch { spot_uusd_per_sec, mins, day } => {
                    let worst_case = worst_case_reservation_uusd(spot_uusd_per_sec, mins);
                    let decision = evaluate_admission(&snap, worst_case, day);

                    // (a) Never admits while suspect_unreaped > 0.
                    if snap.suspect_unreaped_count > 0 {
                        prop_assert_eq!(
                            decision,
                            BudgetDecision::Reject(BudgetRejectReason::SuspectUnreaped)
                        );
                    }

                    if let BudgetDecision::Admit { worst_case_uusd, .. } = decision {
                        let total_committed = snap
                            .fixed_overhead_uusd
                            .saturating_add(snap.month_spot_spent_uusd)
                            .saturating_add(snap.month_reserved_uusd)
                            .saturating_add(worst_case_uusd);
                        // (b) Committed + reserved never exceeds $40.00 (and stays below $36.00 soft cap).
                        prop_assert!(total_committed <= HARD_CAP);
                        prop_assert!(total_committed < SOFT_CAP);

                        snap.month_reserved_uusd =
                            snap.month_reserved_uusd.saturating_add(worst_case_uusd);
                        snap.today_reserved_uusd =
                            snap.today_reserved_uusd.saturating_add(worst_case_uusd);

                        if matches!(job.state, State::Init | State::Archived) {
                            let fresh_lease = Lease {
                                boot_id_hash: now.boot_id_hash,
                                expires_boottime_ns: now.boottime_ns.saturating_add(500_000_000_000),
                                expires_wall_secs: now.wall_epoch_secs.saturating_add(3_600),
                            };
                            job = OffloadState::new(Some(fresh_lease));
                            job = step_offload(
                                &job,
                                OffloadInput::Event {
                                    event: Event::BudgetAdmitted,
                                    now,
                                },
                            )
                            .state;
                            prop_assert_eq!(job.state, State::Admitted);
                        }
                    }
                }
                FuzzOp::CreateOk => {
                    job = step_offload(
                        &job,
                        OffloadInput::Event {
                            event: Event::CreateOk,
                            now,
                        },
                    )
                    .state;
                }
                FuzzOp::SshReady => {
                    job = step_offload(
                        &job,
                        OffloadInput::Event {
                            event: Event::SshReadyAndKeyLoaded,
                            now,
                        },
                    )
                    .state;
                }
                FuzzOp::JobExit => {
                    job = step_offload(
                        &job,
                        OffloadInput::Event {
                            event: Event::JobExited,
                            now,
                        },
                    )
                    .state;
                }
                FuzzOp::DrainFinish => {
                    job = step_offload(
                        &job,
                        OffloadInput::Event {
                            event: Event::DrainComplete,
                            now,
                        },
                    )
                    .state;
                }
                FuzzOp::Preempt => {
                    job = step_offload(
                        &job,
                        OffloadInput::Event {
                            event: Event::PreemptedDeadOrUnreachable,
                            now,
                        },
                    )
                    .state;
                }
                FuzzOp::Stockout => {
                    job = step_offload(&job, OffloadInput::ZoneStockout { now }).state;
                }
                FuzzOp::Suspend { delta_boottime_ns } => {
                    now.boottime_ns = now.boottime_ns.saturating_add(delta_boottime_ns);
                    let prev_state = job.state;
                    job = step_offload(&job, OffloadInput::Tick { now }).state;
                    if let Some(lease) = job.lease
                        && lease.is_stale(now)
                        && matches!(
                            prev_state,
                            State::Admitted
                                | State::Provisioning
                                | State::Running
                                | State::DrainingCache
                        )
                    {
                        prop_assert_eq!(job.state, State::Teardown);
                    }
                }
                FuzzOp::Reboot { new_boot_id } => {
                    now.boot_id_hash = new_boot_id;
                    job = step_offload(&job, OffloadInput::Tick { now }).state;
                }
                FuzzOp::TeardownVerify => {
                    job = step_offload(
                        &job,
                        OffloadInput::Event {
                            event: Event::TeardownVerifiedGone,
                            now,
                        },
                    )
                    .state;
                }
                FuzzOp::TeardownFail => {
                    let prev_state = job.state;
                    let prev_retries = job.retries;
                    job = step_offload(
                        &job,
                        OffloadInput::Event {
                            event: Event::ReapFailed,
                            now,
                        },
                    )
                    .state;
                    if prev_state == State::Teardown {
                        let next_retries = prev_retries.saturating_add(1);
                        if next_retries >= TEARDOWN_MAX_RETRIES {
                            prop_assert_eq!(job.state, State::SuspectUnreaped);
                            snap.suspect_unreaped_count =
                                snap.suspect_unreaped_count.saturating_add(1);
                        } else {
                            prop_assert_eq!(job.state, State::Teardown);
                        }
                    }
                }
                FuzzOp::ReapConfirm => {
                    let prev_state = job.state;
                    job = step_offload(
                        &job,
                        OffloadInput::Event {
                            event: Event::ReapConfirmed,
                            now,
                        },
                    )
                    .state;
                    if prev_state == State::SuspectUnreaped {
                        prop_assert_eq!(job.state, State::VerifiedReaped);
                        snap.suspect_unreaped_count =
                            snap.suspect_unreaped_count.saturating_sub(1);
                    }
                }
                FuzzOp::LedgerReconcile => {
                    job = step_offload(
                        &job,
                        OffloadInput::Event {
                            event: Event::LedgerReconciled,
                            now,
                        },
                    )
                    .state;
                }
            }
        }
    }

    #[test]
    fn e1_hardware_matrix_and_scope_invariants(
        net_idx in 0usize..3,
        img_idx in 0usize..3,
        disk_idx in 0usize..3,
        job_suffix in "[a-z0-9][a-z0-9-]{0,46}[a-z0-9]",
    ) {
        let net = [NetworkMode::Ipv6Only, NetworkMode::DualStack, NetworkMode::Ipv4Only][net_idx];
        let img = [ImageFamily::Debian, ImageFamily::Ubuntu, ImageFamily::Other][img_idx];
        let disk = [DiskType::PdBalanced, DiskType::HyperdiskBalanced, DiskType::LocalNvme][disk_idx];

        // (c) C4*/N4* + PdBalanced always rejected.
        let c4_pd = WorkerSpec {
            machine_type: "c4d-highcpu-32",
            network_mode: NetworkMode::Ipv6Only,
            image_family: ImageFamily::Debian,
            disk_type: DiskType::PdBalanced,
        };
        prop_assert_eq!(
            validate_worker_spec(&c4_pd),
            Err(SpecError::HyperdiskRequiredForGeneration)
        );

        // (d) LSSD on c3d-highcpu-60 (and c4d-highcpu-32) always rejected.
        let c3d60_lssd = WorkerSpec {
            machine_type: "c3d-highcpu-60",
            network_mode: NetworkMode::Ipv6Only,
            image_family: ImageFamily::Ubuntu,
            disk_type: DiskType::LocalNvme,
        };
        prop_assert_eq!(
            validate_worker_spec(&c3d60_lssd),
            Err(SpecError::LocalNvmeUnsupported)
        );

        let c4d_lssd = WorkerSpec {
            machine_type: "c4d-highcpu-32",
            network_mode: NetworkMode::Ipv6Only,
            image_family: ImageFamily::Debian,
            disk_type: DiskType::LocalNvme,
        };
        prop_assert_eq!(
            validate_worker_spec(&c4d_lssd),
            Err(SpecError::LocalNvmeUnsupported)
        );

        // Sweep all 7 profiles against arbitrary network/image/disk combinations.
        for profile in &PROFILES {
            let spec = WorkerSpec {
                machine_type: profile.machine_type,
                network_mode: net,
                image_family: img,
                disk_type: disk,
            };
            let res = validate_worker_spec(&spec);
            if net != NetworkMode::Ipv6Only {
                prop_assert_eq!(res, Err(SpecError::NetworkNotIpv6Only));
            } else if img == ImageFamily::Other {
                prop_assert_eq!(res, Err(SpecError::UnsupportedImageFamily));
            } else if profile.requires_hyperdisk && disk == DiskType::PdBalanced {
                prop_assert_eq!(res, Err(SpecError::HyperdiskRequiredForGeneration));
            } else if disk == DiskType::LocalNvme && !profile.supports_lssd {
                prop_assert_eq!(res, Err(SpecError::LocalNvmeUnsupported));
            } else {
                prop_assert!(res.is_ok());
            }
        }

        // (e) Deny-listed resources always rejected regardless of labels.
        for protected in &HARD_DENY_LIST {
            prop_assert_eq!(
                classify_resource(protected, Some(MANAGED_LABEL_VAL), None),
                ResourceClass::DenyListed
            );
            prop_assert_eq!(
                classify_resource(protected, None, Some(LEGACY_MANAGED_LABEL_VAL)),
                ResourceClass::DenyListed
            );
        }

        // Valid offload-<job> with nomos-offload label is ScopedManaged.
        let valid_name = format!("offload-{job_suffix}");
        prop_assert_eq!(
            classify_resource(&valid_name, Some(MANAGED_LABEL_VAL), None),
            ResourceClass::ScopedManaged
        );
        // Legacy offload-port is LegacyAuditOnly (never auto-mutated).
        prop_assert_eq!(
            classify_resource(&valid_name, None, Some(LEGACY_MANAGED_LABEL_VAL)),
            ResourceClass::LegacyAuditOnly
        );
    }
}

#[test]
fn caller_supplied_deny_list_overrides_managed_labels() {
    let extra = ["fleet-primary-db", "offload-protected-singleton"];
    assert_eq!(
        classify_resource_with_deny_list(
            "offload-protected-singleton",
            Some(MANAGED_LABEL_VAL),
            None,
            &extra
        ),
        ResourceClass::DenyListed
    );
    assert_eq!(
        classify_resource_with_deny_list(
            "offload-worker-42",
            Some(MANAGED_LABEL_VAL),
            None,
            &extra
        ),
        ResourceClass::ScopedManaged
    );
}
