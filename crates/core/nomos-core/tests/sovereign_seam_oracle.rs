//! Verifier oracle tests for `nomos_core::dataplane::seam` (ADR 0038, Slice 29).

use nomos_core::dataplane::{
    MAX_SEAM_ENDPOINTS, SeamActionKind, SeamEndpointObservation, SeamIndeterminateReason,
    SeamPlanError, SeamVarianceReason, SeamWiringPlan, SocketProbeStatus, SovereignSeamAssessment,
    SovereignServiceRole, assess_sovereign_service_seam, plan_sovereign_seam_wiring,
};

fn ep(
    role: SovereignServiceRole,
    socket_path: &'static str,
    dev_ingress_addr: Option<&'static str>,
    probe: SocketProbeStatus,
) -> SeamEndpointObservation<'static> {
    SeamEndpointObservation {
        role,
        socket_path,
        dev_ingress_addr,
        probe,
    }
}

#[test]
fn sovereign_seam_indeterminate_probe_and_dependency_order_oracle() {
    // Empty slice is missing required Spindle observation -> Indeterminate (N4/N13).
    assert_eq!(
        assess_sovereign_service_seam(&[]),
        SovereignSeamAssessment::Indeterminate(
            SeamIndeterminateReason::MissingRequiredObservation(SovereignServiceRole::Spindle),
        )
    );
    let empty_err = plan_sovereign_seam_wiring(&[]).unwrap_err();
    assert_eq!(
        empty_err,
        SeamPlanError::Indeterminate(SeamIndeterminateReason::MissingRequiredObservation(
            SovereignServiceRole::Spindle,
        ))
    );
    assert!(!format!("{empty_err}").is_empty());

    // Missing Spindle with Acumen present -> Indeterminate(MissingRequiredObservation(Spindle)).
    let missing_spindle = [ep(
        SovereignServiceRole::Acumen,
        "/run/acumen/acumen.sock",
        None,
        SocketProbeStatus::Reachable,
    )];
    assert_eq!(
        assess_sovereign_service_seam(&missing_spindle),
        SovereignSeamAssessment::Indeterminate(
            SeamIndeterminateReason::MissingRequiredObservation(SovereignServiceRole::Spindle),
        )
    );
    assert_eq!(
        plan_sovereign_seam_wiring(&missing_spindle),
        Err(SeamPlanError::Indeterminate(
            SeamIndeterminateReason::MissingRequiredObservation(SovereignServiceRole::Spindle),
        ))
    );

    // Missing Acumen with Spindle present -> Indeterminate(MissingRequiredObservation(Acumen)).
    let missing_acumen = [ep(
        SovereignServiceRole::Spindle,
        "/run/fabrico11y/spindle.sock",
        None,
        SocketProbeStatus::Reachable,
    )];
    assert_eq!(
        assess_sovereign_service_seam(&missing_acumen),
        SovereignSeamAssessment::Indeterminate(
            SeamIndeterminateReason::MissingRequiredObservation(SovereignServiceRole::Acumen),
        )
    );
    assert_eq!(
        plan_sovereign_seam_wiring(&missing_acumen),
        Err(SeamPlanError::Indeterminate(
            SeamIndeterminateReason::MissingRequiredObservation(SovereignServiceRole::Acumen),
        ))
    );

    // ProbeFailed on any role -> Indeterminate(ProbeFailed(role)), never Variance.
    for failed_role in [
        SovereignServiceRole::Spindle,
        SovereignServiceRole::Acumen,
        SovereignServiceRole::HexCore,
        SovereignServiceRole::Milieu,
    ] {
        let probe_spindle = if failed_role == SovereignServiceRole::Spindle {
            SocketProbeStatus::ProbeFailed
        } else {
            SocketProbeStatus::Reachable
        };
        let probe_acumen = if failed_role == SovereignServiceRole::Acumen {
            SocketProbeStatus::ProbeFailed
        } else {
            SocketProbeStatus::Reachable
        };
        let probe_hexcore = if failed_role == SovereignServiceRole::HexCore {
            SocketProbeStatus::ProbeFailed
        } else {
            SocketProbeStatus::Reachable
        };
        let probe_milieu = if failed_role == SovereignServiceRole::Milieu {
            SocketProbeStatus::ProbeFailed
        } else {
            SocketProbeStatus::Reachable
        };
        let endpoints = [
            ep(
                SovereignServiceRole::Spindle,
                "/run/fabrico11y/spindle.sock",
                None,
                probe_spindle,
            ),
            ep(
                SovereignServiceRole::Acumen,
                "/run/acumen/acumen.sock",
                None,
                probe_acumen,
            ),
            ep(
                SovereignServiceRole::HexCore,
                "/run/hexcore/hexcore.sock",
                None,
                probe_hexcore,
            ),
            ep(
                SovereignServiceRole::Milieu,
                "/run/milieu/gateway.sock",
                Some("127.0.0.1:7420"),
                probe_milieu,
            ),
        ];
        assert_eq!(
            assess_sovereign_service_seam(&endpoints),
            SovereignSeamAssessment::Indeterminate(SeamIndeterminateReason::ProbeFailed(
                failed_role
            ))
        );
        let probe_err = plan_sovereign_seam_wiring(&endpoints).unwrap_err();
        assert_eq!(
            probe_err,
            SeamPlanError::Indeterminate(SeamIndeterminateReason::ProbeFailed(failed_role))
        );
        assert!(!format!("{probe_err}").is_empty());
    }

    // Reversed input [Milieu, HexCore, Acumen, Spindle] all Absent -> strict canonical order
    // [ProvisionSpindle, ProvisionAcumen, WireHexCore, WireMilieu].
    let reversed_all_absent = [
        ep(
            SovereignServiceRole::Milieu,
            "/run/milieu/gateway.sock",
            Some("127.0.0.1:7420"),
            SocketProbeStatus::Absent,
        ),
        ep(
            SovereignServiceRole::HexCore,
            "/run/hexcore/hexcore.sock",
            None,
            SocketProbeStatus::Absent,
        ),
        ep(
            SovereignServiceRole::Acumen,
            "/run/acumen/acumen.sock",
            None,
            SocketProbeStatus::Absent,
        ),
        ep(
            SovereignServiceRole::Spindle,
            "/run/fabrico11y/spindle.sock",
            None,
            SocketProbeStatus::Absent,
        ),
    ];
    assert_eq!(
        assess_sovereign_service_seam(&reversed_all_absent),
        SovereignSeamAssessment::Variance(SeamVarianceReason::EndpointAbsent(
            SovereignServiceRole::Milieu,
        ))
    );
    let full_plan = plan_sovereign_seam_wiring(&reversed_all_absent).unwrap();
    assert_eq!(
        full_plan.as_slice(),
        &[
            SeamActionKind::ProvisionSpindle,
            SeamActionKind::ProvisionAcumen,
            SeamActionKind::WireHexCore,
            SeamActionKind::WireMilieu,
        ]
    );
    assert_eq!(full_plan.len(), 4);
    assert!(!full_plan.is_empty());

    // Partial absent subsets in reversed order still emit canonical Spindle -> Acumen -> HexCore -> Milieu.
    let subset_spindle_hexcore = [
        ep(
            SovereignServiceRole::Milieu,
            "/run/milieu/gateway.sock",
            Some("[::1]:7420"),
            SocketProbeStatus::Absent,
        ),
        ep(
            SovereignServiceRole::HexCore,
            "/run/hexcore/hexcore.sock",
            None,
            SocketProbeStatus::Absent,
        ),
        ep(
            SovereignServiceRole::Acumen,
            "/run/acumen/acumen.sock",
            None,
            SocketProbeStatus::Reachable,
        ),
        ep(
            SovereignServiceRole::Spindle,
            "/run/fabrico11y/spindle.sock",
            None,
            SocketProbeStatus::Absent,
        ),
    ];
    let subset_plan = plan_sovereign_seam_wiring(&subset_spindle_hexcore).unwrap();
    assert_eq!(
        subset_plan.as_slice(),
        &[
            SeamActionKind::ProvisionSpindle,
            SeamActionKind::WireHexCore,
            SeamActionKind::WireMilieu,
        ]
    );
    assert_eq!(subset_plan.len(), 3);
    assert!(!subset_plan.is_empty());

    let single_acumen_absent = [
        ep(
            SovereignServiceRole::Acumen,
            "/run/acumen/acumen.sock",
            None,
            SocketProbeStatus::Absent,
        ),
        ep(
            SovereignServiceRole::Spindle,
            "/run/fabrico11y/spindle.sock",
            None,
            SocketProbeStatus::Reachable,
        ),
    ];
    let acumen_plan = plan_sovereign_seam_wiring(&single_acumen_absent).unwrap();
    assert_eq!(acumen_plan.as_slice(), &[SeamActionKind::ProvisionAcumen]);
    assert_eq!(acumen_plan.len(), 1);
    assert!(!acumen_plan.is_empty());

    // All reachable -> Satisfied and empty plan.
    let all_reachable = [
        ep(
            SovereignServiceRole::Spindle,
            "/run/fabrico11y/spindle.sock",
            Some("127.0.0.1:8080"),
            SocketProbeStatus::Reachable,
        ),
        ep(
            SovereignServiceRole::Acumen,
            "/run/acumen/acumen.sock",
            Some("[::1]:9090"),
            SocketProbeStatus::Reachable,
        ),
        ep(
            SovereignServiceRole::HexCore,
            "/run/hexcore/hexcore.sock",
            None,
            SocketProbeStatus::Reachable,
        ),
        ep(
            SovereignServiceRole::Milieu,
            "/run/milieu/gateway.sock",
            Some("127.0.0.1:7420"),
            SocketProbeStatus::Reachable,
        ),
    ];
    assert_eq!(
        assess_sovereign_service_seam(&all_reachable),
        SovereignSeamAssessment::Satisfied
    );
    let empty_plan = plan_sovereign_seam_wiring(&all_reachable).unwrap();
    assert_eq!(empty_plan, SeamWiringPlan::empty());
    assert_eq!(empty_plan.as_slice(), &[]);
    assert_eq!(empty_plan.len(), 0);
    assert!(empty_plan.is_empty());
}

#[test]
fn sovereign_seam_boundary_rejection_oracle() {
    // Ephemeral and invalid socket paths must be rejected with EphemeralOrInvalidSocketPath.
    let invalid_paths = [
        "/tmp",
        "/tmp/spindle.sock",
        "/dev/shm",
        "/dev/shm/spindle.sock",
        "",
        "/",
        "spindle.sock",
    ];
    for bad_path in invalid_paths {
        let endpoints = [
            ep(
                SovereignServiceRole::Spindle,
                bad_path,
                None,
                SocketProbeStatus::Reachable,
            ),
            ep(
                SovereignServiceRole::Acumen,
                "/run/acumen/acumen.sock",
                None,
                SocketProbeStatus::Reachable,
            ),
        ];
        assert_eq!(
            assess_sovereign_service_seam(&endpoints),
            SovereignSeamAssessment::Variance(SeamVarianceReason::EphemeralOrInvalidSocketPath(
                SovereignServiceRole::Spindle,
            ))
        );
        let err = plan_sovereign_seam_wiring(&endpoints).unwrap_err();
        assert_eq!(
            err,
            SeamPlanError::BoundaryViolation(SeamVarianceReason::EphemeralOrInvalidSocketPath(
                SovereignServiceRole::Spindle,
            ))
        );
        assert!(!format!("{err}").is_empty());
    }

    // Exact path.len() == 2 minimum absolute path boundary (kills ge-to-gt on len >= 2).
    let min_len_endpoints = [
        ep(
            SovereignServiceRole::Spindle,
            "/s",
            None,
            SocketProbeStatus::Reachable,
        ),
        ep(
            SovereignServiceRole::Acumen,
            "/a",
            None,
            SocketProbeStatus::Reachable,
        ),
    ];
    assert_eq!(
        assess_sovereign_service_seam(&min_len_endpoints),
        SovereignSeamAssessment::Satisfied
    );
    assert_eq!(
        plan_sovereign_seam_wiring(&min_len_endpoints),
        Ok(SeamWiringPlan::empty())
    );

    // Non-loopback or malformed dev_ingress_addr values must be rejected with NonLoopbackDevIngress.
    let invalid_ingress = [
        "0.0.0.0:8080",
        "[::]:8080",
        "10.0.0.1:8080",
        "127.0.0.1:",
        "127.0.0.1:abc",
        "[::1]:",
        "[::1]:abc",
    ];
    for bad_addr in invalid_ingress {
        let endpoints = [
            ep(
                SovereignServiceRole::Spindle,
                "/run/fabrico11y/spindle.sock",
                None,
                SocketProbeStatus::Reachable,
            ),
            ep(
                SovereignServiceRole::Acumen,
                "/run/acumen/acumen.sock",
                Some(bad_addr),
                SocketProbeStatus::Reachable,
            ),
        ];
        assert_eq!(
            assess_sovereign_service_seam(&endpoints),
            SovereignSeamAssessment::Variance(SeamVarianceReason::NonLoopbackDevIngress(
                SovereignServiceRole::Acumen,
            ))
        );
        let err = plan_sovereign_seam_wiring(&endpoints).unwrap_err();
        assert_eq!(
            err,
            SeamPlanError::BoundaryViolation(SeamVarianceReason::NonLoopbackDevIngress(
                SovereignServiceRole::Acumen,
            ))
        );
        assert!(!format!("{err}").is_empty());
    }

    // Valid loopback dev_ingress_addr variants must be accepted.
    let valid_ingress = ["127.0.0.1", "::1", "[::1]", "127.0.0.1:8080", "[::1]:8080"];
    for good_addr in valid_ingress {
        let endpoints = [
            ep(
                SovereignServiceRole::Spindle,
                "/run/fabrico11y/spindle.sock",
                Some(good_addr),
                SocketProbeStatus::Reachable,
            ),
            ep(
                SovereignServiceRole::Acumen,
                "/run/acumen/acumen.sock",
                None,
                SocketProbeStatus::Reachable,
            ),
        ];
        assert_eq!(
            assess_sovereign_service_seam(&endpoints),
            SovereignSeamAssessment::Satisfied
        );
        assert_eq!(
            plan_sovereign_seam_wiring(&endpoints),
            Ok(SeamWiringPlan::empty())
        );
    }

    // Duplicate roles must be rejected with DuplicateRole.
    let duplicate_spindle = [
        ep(
            SovereignServiceRole::Spindle,
            "/run/fabrico11y/spindle.sock",
            None,
            SocketProbeStatus::Reachable,
        ),
        ep(
            SovereignServiceRole::Spindle,
            "/run/fabrico11y/spindle-2.sock",
            None,
            SocketProbeStatus::Reachable,
        ),
        ep(
            SovereignServiceRole::Acumen,
            "/run/acumen/acumen.sock",
            None,
            SocketProbeStatus::Reachable,
        ),
    ];
    assert_eq!(
        assess_sovereign_service_seam(&duplicate_spindle),
        SovereignSeamAssessment::Variance(SeamVarianceReason::DuplicateRole(
            SovereignServiceRole::Spindle,
        ))
    );
    assert_eq!(
        plan_sovereign_seam_wiring(&duplicate_spindle),
        Err(SeamPlanError::BoundaryViolation(
            SeamVarianceReason::DuplicateRole(SovereignServiceRole::Spindle),
        ))
    );

    // Exact MAX_SEAM_ENDPOINTS (8) vs 9 boundary:
    // Length 8 is within capacity (fails on DuplicateRole, not InvalidEndpointCount).
    // Length 9 exceeds MAX_SEAM_ENDPOINTS -> InvalidEndpointCount.
    assert_eq!(MAX_SEAM_ENDPOINTS, 8);
    let sample = ep(
        SovereignServiceRole::Spindle,
        "/run/fabrico11y/spindle.sock",
        None,
        SocketProbeStatus::Reachable,
    );
    let eight_endpoints = [sample; MAX_SEAM_ENDPOINTS];
    assert_eq!(
        assess_sovereign_service_seam(&eight_endpoints),
        SovereignSeamAssessment::Variance(SeamVarianceReason::DuplicateRole(
            SovereignServiceRole::Spindle,
        ))
    );
    let nine_endpoints = [sample; MAX_SEAM_ENDPOINTS + 1];
    assert_eq!(
        assess_sovereign_service_seam(&nine_endpoints),
        SovereignSeamAssessment::Variance(SeamVarianceReason::InvalidEndpointCount)
    );
    let count_err = plan_sovereign_seam_wiring(&nine_endpoints).unwrap_err();
    assert_eq!(
        count_err,
        SeamPlanError::BoundaryViolation(SeamVarianceReason::InvalidEndpointCount)
    );
    assert!(!format!("{count_err}").is_empty());
}
