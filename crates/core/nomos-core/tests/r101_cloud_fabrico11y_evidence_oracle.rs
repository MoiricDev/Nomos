//! Frozen black-box oracle for declarative Google Cloud iterable `FabricO11y`
//! observability store planning (`ObservabilityStoreProfile`, `SpindleEnrollmentPlan`)
//! and fail-closed `CanonicalEvidenceBarrier` experiment checkability (`SM-O11Y-001`).

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use nomos_core::assessment::{Assessment, Variance};
use nomos_core::observability_store::{
    CanonicalEvidenceBarrier, EvidenceBarrierObservation, EvidenceBarrierRejectReason,
    EvidenceBarrierVerdict, FABRICO11Y_CANONICAL_BASE_DIR, FABRICO11Y_CANONICAL_SUBDIR,
    FABRICO11Y_MAX_CONCURRENT_CONNECTIONS, FABRICO11Y_MAX_ENROLLED_ORIGINS,
    FABRICO11Y_MAX_ORIGIN_ID_LEN, FABRICO11Y_PROJECTION_SUBDIR, FABRICO11Y_TELEMETRY_SUBDIR,
    ObservabilityStoreProfile, ObservabilityStoreRejectReason, SpindleEnrollmentPlan,
    SpindleOriginSpec, SpotTerminationAction, plan_observability_store, verify_evidence_barrier,
};

fn base_store_profile() -> ObservabilityStoreProfile {
    ObservabilityStoreProfile {
        data_root: FABRICO11Y_CANONICAL_BASE_DIR.to_owned(),
        reader_credential_file: "/var/lib/fabrico11y/credentials/reader.tok".to_owned(),
        detached_persistent_disk: true,
        mount_is_tmpfs: false,
        quota_bytes: 17_179_869_184,
        projection_quota_bytes: 17_179_869_184,
        listen_addr: IpAddr::V4(Ipv4Addr::LOCALHOST),
        listen_port: 17_440,
        max_connections: 32,
        termination_action: SpotTerminationAction::Stop,
        auto_delete_data_disk: false,
        origins: vec![
            SpindleOriginSpec {
                origin_id: "g15-01".to_owned(),
                credential_file: "/etc/nomos/spindle/g15-01.tok".to_owned(),
            },
            SpindleOriginSpec {
                origin_id: "blade_01-prod".to_owned(),
                credential_file: "/etc/nomos/spindle_blade-01.tok".to_owned(),
            },
            SpindleOriginSpec {
                origin_id: "colab-moirai".to_owned(),
                credential_file: "/var/lib/fabrico11y/credentials/colab-moirai.tok".to_owned(),
            },
        ],
    }
}

#[test]
fn observability_store_profile_and_spindle_enrollment_plan_oracle() {
    assert_eq!(FABRICO11Y_MAX_CONCURRENT_CONNECTIONS, 32);
    assert_eq!(FABRICO11Y_MAX_ENROLLED_ORIGINS, 32);
    assert_eq!(FABRICO11Y_MAX_ORIGIN_ID_LEN, 64);
    assert_eq!(FABRICO11Y_CANONICAL_BASE_DIR, "/var/lib/fabrico11y");
    assert_eq!(FABRICO11Y_CANONICAL_SUBDIR, "/var/lib/fabrico11y/canonical");
    assert_eq!(
        FABRICO11Y_PROJECTION_SUBDIR,
        "/var/lib/fabrico11y/projection"
    );
    assert_eq!(FABRICO11Y_TELEMETRY_SUBDIR, "/var/lib/fabrico11y/telemetry");

    assert_eq!(SpotTerminationAction::Stop.as_str(), "STOP");
    assert_eq!(SpotTerminationAction::Delete.as_str(), "DELETE");
    assert_eq!(SpotTerminationAction::Stop.to_string(), "STOP");
    assert_eq!(SpotTerminationAction::Delete.to_string(), "DELETE");

    // 1. Valid IPv4 loopback store profile emits canonically sorted SpindleEnrollmentPlan.
    let valid = base_store_profile();
    let plan = plan_observability_store(&valid).expect("valid store plan");
    assert_eq!(
        plan,
        SpindleEnrollmentPlan {
            canonical_dir: "/var/lib/fabrico11y/canonical".to_owned(),
            projection_dir: "/var/lib/fabrico11y/projection".to_owned(),
            telemetry_dir: "/var/lib/fabrico11y/telemetry".to_owned(),
            reader_credential_file: "/var/lib/fabrico11y/credentials/reader.tok".to_owned(),
            listen_endpoint: "127.0.0.1:17440".to_owned(),
            max_connections: 32,
            quota_bytes: 17_179_869_184,
            projection_quota_bytes: 17_179_869_184,
            termination_action: SpotTerminationAction::Stop,
            auto_delete_data_disk: false,
            enrolled_origins: vec![
                SpindleOriginSpec {
                    origin_id: "blade_01-prod".to_owned(),
                    credential_file: "/etc/nomos/spindle_blade-01.tok".to_owned(),
                },
                SpindleOriginSpec {
                    origin_id: "colab-moirai".to_owned(),
                    credential_file: "/var/lib/fabrico11y/credentials/colab-moirai.tok".to_owned(),
                },
                SpindleOriginSpec {
                    origin_id: "g15-01".to_owned(),
                    credential_file: "/etc/nomos/spindle/g15-01.tok".to_owned(),
                },
            ],
        }
    );

    // 2. Valid IPv6 loopback (`::1`), WireGuard ULA (`fd4e:6f6d:6f73::/48`), nested canonical root,
    //    `max_connections = 1`, `32` enrolled origins, and `64`-byte origin identifier succeed.
    let ipv6_loop = ObservabilityStoreProfile {
        data_root: "/var/lib/fabrico11y/instance-01".to_owned(),
        listen_addr: IpAddr::V6(Ipv6Addr::LOCALHOST),
        listen_port: 17_441,
        max_connections: 1,
        origins: vec![SpindleOriginSpec {
            origin_id: "a".repeat(FABRICO11Y_MAX_ORIGIN_ID_LEN),
            credential_file: "/etc/nomos/max64.tok".to_owned(),
        }],
        ..base_store_profile()
    };
    let ipv6_plan = plan_observability_store(&ipv6_loop).expect("ipv6 loopback plan");
    assert_eq!(
        ipv6_plan.canonical_dir,
        "/var/lib/fabrico11y/instance-01/canonical"
    );
    assert_eq!(
        ipv6_plan.projection_dir,
        "/var/lib/fabrico11y/instance-01/projection"
    );
    assert_eq!(
        ipv6_plan.telemetry_dir,
        "/var/lib/fabrico11y/instance-01/telemetry"
    );
    assert_eq!(ipv6_plan.listen_endpoint, "[::1]:17441");
    assert_eq!(ipv6_plan.max_connections, 1);

    let ula_addr: Ipv6Addr = "fd4e:6f6d:6f73:1::11".parse().expect("parse ula");
    let mut max_origins = Vec::with_capacity(32);
    for idx in 0..32 {
        max_origins.push(SpindleOriginSpec {
            origin_id: format!("origin-{idx:02}"),
            credential_file: format!("/etc/nomos/spindle/origin-{idx:02}.tok"),
        });
    }
    let ula_profile = ObservabilityStoreProfile {
        listen_addr: IpAddr::V6(ula_addr),
        origins: max_origins,
        ..base_store_profile()
    };
    let ula_plan = plan_observability_store(&ula_profile).expect("wireguard ula 32-origin plan");
    assert_eq!(ula_plan.listen_endpoint, "[fd4e:6f6d:6f73:1::11]:17440");
    assert_eq!(ula_plan.enrolled_origins.len(), 32);

    // 3. Relative, root, traversal, duplicate-slash, trailing-slash, or malformed data_root paths fail closed.
    for bad_root in [
        "",
        "/",
        "var/lib/fabrico11y",
        "/var/lib/fabrico11y/",
        "/var//lib/fabrico11y",
        "/var/./lib/fabrico11y",
        "/var/../lib/fabrico11y",
        "/var/lib/fabrico11y/bad=secret",
        "/var/lib/fabrico11y/bad space",
    ] {
        let p = ObservabilityStoreProfile {
            data_root: bad_root.to_owned(),
            ..base_store_profile()
        };
        assert_eq!(
            plan_observability_store(&p),
            Err(ObservabilityStoreRejectReason::InvalidDataRootPath),
            "expected InvalidDataRootPath for `{bad_root}`"
        );
    }

    // 4. Volatile or Nix store data_root paths fail closed.
    for volatile_root in [
        "/tmp",
        "/tmp/fabrico11y",
        "/var/tmp/fabrico11y",
        "/dev/shm/fabrico11y",
        "/run/shm/fabrico11y",
        "/nix/store/0123456789abcdef-fabrico11y",
    ] {
        let p = ObservabilityStoreProfile {
            data_root: volatile_root.to_owned(),
            ..base_store_profile()
        };
        assert_eq!(
            plan_observability_store(&p),
            Err(ObservabilityStoreRejectReason::VolatileDataRoot),
            "expected VolatileDataRoot for `{volatile_root}`"
        );
    }

    // 5. Non-canonical persistent paths outside `/var/lib/fabrico11y` fail closed.
    for non_canonical in ["/opt/fabrico11y", "/var/lib/fabrico11y_fake"] {
        let p = ObservabilityStoreProfile {
            data_root: non_canonical.to_owned(),
            ..base_store_profile()
        };
        assert_eq!(
            plan_observability_store(&p),
            Err(ObservabilityStoreRejectReason::NonCanonicalDataRoot),
            "expected NonCanonicalDataRoot for `{non_canonical}`"
        );
    }

    // 6. tmpfs mount, missing detached persistent disk, zero quotas, and zero port fail closed.
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            mount_is_tmpfs: true,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::TmpfsMountForbidden)
    );
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            detached_persistent_disk: false,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::DetachedPersistentDiskRequired)
    );
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            quota_bytes: 0,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::ZeroCanonicalQuota)
    );
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            projection_quota_bytes: 0,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::ZeroProjectionQuota)
    );
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            listen_port: 0,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::ZeroListenPort)
    );

    // 7. Wildcard (`0.0.0.0`, `[::]`), non-loopback IPv4, public IPv6, and non-Nomos ULA listeners fail closed.
    for bad_addr in [
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V4(Ipv4Addr::new(10, 77, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10)),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        IpAddr::V6("fd00::1".parse().expect("fd00")),
        IpAddr::V6("fd4e:6f6d:6f74::1".parse().expect("wrong /48")),
        IpAddr::V6("2001:db8::1".parse().expect("public v6")),
    ] {
        assert_eq!(
            plan_observability_store(&ObservabilityStoreProfile {
                listen_addr: bad_addr,
                ..base_store_profile()
            }),
            Err(ObservabilityStoreRejectReason::UnapprovedListenAddress),
            "expected UnapprovedListenAddress for `{bad_addr}`"
        );
    }

    // 8. `max_connections` bounds (`1..=32`) and Spot STOP / non-auto-delete disk preservation enforced.
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            max_connections: 0,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::ZeroMaxConnections)
    );
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            max_connections: 33,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::MaxConnectionsExceedsCap)
    );
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            termination_action: SpotTerminationAction::Delete,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::NonStopTerminationAction)
    );
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            auto_delete_data_disk: true,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::AutoDeleteDataDiskForbidden)
    );

    // 9. Origin cardinality (`1..=32`), identifier hygiene, credential path safety, and uniqueness enforced.
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            origins: Vec::new(),
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::EmptyOriginSet)
    );
    let mut thirty_three = Vec::with_capacity(33);
    for idx in 0..33 {
        thirty_three.push(SpindleOriginSpec {
            origin_id: format!("node-{idx:02}"),
            credential_file: format!("/etc/nomos/node-{idx:02}.tok"),
        });
    }
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            origins: thirty_three,
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::TooManyOrigins)
    );

    for bad_id in [
        String::new(),
        "a".repeat(65),
        "blade.01".to_owned(),
        "blade/01".to_owned(),
        "blade=secret".to_owned(),
    ] {
        assert_eq!(
            plan_observability_store(&ObservabilityStoreProfile {
                origins: vec![SpindleOriginSpec {
                    origin_id: bad_id.clone(),
                    credential_file: "/etc/nomos/valid.tok".to_owned(),
                }],
                ..base_store_profile()
            }),
            Err(ObservabilityStoreRejectReason::InvalidOriginId),
            "expected InvalidOriginId for `{bad_id}`"
        );
    }

    for bad_cred in [
        "",
        "/",
        "creds/blade.tok",
        "/etc/nomos/../blade.tok",
        "/etc/nomos/./blade.tok",
        "/etc/nomos//blade.tok",
        "/etc/nomos/blade.tok/",
        "Bearer inline-secret-token",
        "/etc/nomos/token=inline-secret",
    ] {
        assert_eq!(
            plan_observability_store(&ObservabilityStoreProfile {
                origins: vec![SpindleOriginSpec {
                    origin_id: "blade".to_owned(),
                    credential_file: bad_cred.to_owned(),
                }],
                ..base_store_profile()
            }),
            Err(ObservabilityStoreRejectReason::InvalidCredentialPath),
            "expected InvalidCredentialPath for `{bad_cred}`"
        );
    }

    for volatile_cred in [
        "/tmp/blade.tok",
        "/var/tmp/blade.tok",
        "/dev/shm/blade.tok",
        "/run/shm/blade.tok",
        "/nix/store/0123456789abcdef-blade.tok",
    ] {
        assert_eq!(
            plan_observability_store(&ObservabilityStoreProfile {
                origins: vec![SpindleOriginSpec {
                    origin_id: "blade".to_owned(),
                    credential_file: volatile_cred.to_owned(),
                }],
                ..base_store_profile()
            }),
            Err(ObservabilityStoreRejectReason::VolatileCredentialPath),
            "expected VolatileCredentialPath for `{volatile_cred}`"
        );
    }

    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            origins: vec![
                SpindleOriginSpec {
                    origin_id: "blade".to_owned(),
                    credential_file: "/etc/nomos/blade-a.tok".to_owned(),
                },
                SpindleOriginSpec {
                    origin_id: "blade".to_owned(),
                    credential_file: "/etc/nomos/blade-b.tok".to_owned(),
                },
            ],
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::DuplicateOriginId)
    );
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            origins: vec![
                SpindleOriginSpec {
                    origin_id: "blade".to_owned(),
                    credential_file: "/etc/nomos/shared.tok".to_owned(),
                },
                SpindleOriginSpec {
                    origin_id: "g15-01".to_owned(),
                    credential_file: "/etc/nomos/shared.tok".to_owned(),
                },
            ],
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::DuplicateCredentialPath)
    );
    assert_eq!(
        plan_observability_store(&ObservabilityStoreProfile {
            reader_credential_file: "/etc/nomos/reader-collide.tok".to_owned(),
            origins: vec![SpindleOriginSpec {
                origin_id: "blade".to_owned(),
                credential_file: "/etc/nomos/reader-collide.tok".to_owned(),
            }],
            ..base_store_profile()
        }),
        Err(ObservabilityStoreRejectReason::DuplicateCredentialPath)
    );

    for bad_reader_cred in [
        "",
        "/",
        "credentials/reader.tok",
        "/var/lib/../reader.tok",
        "Bearer inline-reader-secret",
    ] {
        assert_eq!(
            plan_observability_store(&ObservabilityStoreProfile {
                reader_credential_file: bad_reader_cred.to_owned(),
                ..base_store_profile()
            }),
            Err(ObservabilityStoreRejectReason::InvalidReaderCredentialPath),
            "expected InvalidReaderCredentialPath for `{bad_reader_cred}`"
        );
    }

    for volatile_reader_cred in [
        "/tmp/reader.tok",
        "/var/tmp/reader.tok",
        "/dev/shm/reader.tok",
        "/run/shm/reader.tok",
        "/nix/store/0123456789abcdef-reader.tok",
    ] {
        assert_eq!(
            plan_observability_store(&ObservabilityStoreProfile {
                reader_credential_file: volatile_reader_cred.to_owned(),
                ..base_store_profile()
            }),
            Err(ObservabilityStoreRejectReason::VolatileReaderCredentialPath),
            "expected VolatileReaderCredentialPath for `{volatile_reader_cred}`"
        );
    }

    // 10. Every reject reason exposes stable kebab/snake `.as_str()` and `Display`.
    let all_store_reasons = [
        (
            ObservabilityStoreRejectReason::InvalidDataRootPath,
            "invalid_data_root_path",
        ),
        (
            ObservabilityStoreRejectReason::VolatileDataRoot,
            "volatile_data_root",
        ),
        (
            ObservabilityStoreRejectReason::NonCanonicalDataRoot,
            "non_canonical_data_root",
        ),
        (
            ObservabilityStoreRejectReason::TmpfsMountForbidden,
            "tmpfs_mount_forbidden",
        ),
        (
            ObservabilityStoreRejectReason::DetachedPersistentDiskRequired,
            "detached_persistent_disk_required",
        ),
        (
            ObservabilityStoreRejectReason::ZeroCanonicalQuota,
            "zero_canonical_quota",
        ),
        (
            ObservabilityStoreRejectReason::ZeroProjectionQuota,
            "zero_projection_quota",
        ),
        (
            ObservabilityStoreRejectReason::ZeroListenPort,
            "zero_listen_port",
        ),
        (
            ObservabilityStoreRejectReason::UnapprovedListenAddress,
            "unapproved_listen_address",
        ),
        (
            ObservabilityStoreRejectReason::ZeroMaxConnections,
            "zero_max_connections",
        ),
        (
            ObservabilityStoreRejectReason::MaxConnectionsExceedsCap,
            "max_connections_exceeds_cap",
        ),
        (
            ObservabilityStoreRejectReason::NonStopTerminationAction,
            "non_stop_termination_action",
        ),
        (
            ObservabilityStoreRejectReason::AutoDeleteDataDiskForbidden,
            "auto_delete_data_disk_forbidden",
        ),
        (
            ObservabilityStoreRejectReason::EmptyOriginSet,
            "empty_origin_set",
        ),
        (
            ObservabilityStoreRejectReason::TooManyOrigins,
            "too_many_origins",
        ),
        (
            ObservabilityStoreRejectReason::InvalidOriginId,
            "invalid_origin_id",
        ),
        (
            ObservabilityStoreRejectReason::InvalidReaderCredentialPath,
            "invalid_reader_credential_path",
        ),
        (
            ObservabilityStoreRejectReason::VolatileReaderCredentialPath,
            "volatile_reader_credential_path",
        ),
        (
            ObservabilityStoreRejectReason::InvalidCredentialPath,
            "invalid_credential_path",
        ),
        (
            ObservabilityStoreRejectReason::VolatileCredentialPath,
            "volatile_credential_path",
        ),
        (
            ObservabilityStoreRejectReason::DuplicateOriginId,
            "duplicate_origin_id",
        ),
        (
            ObservabilityStoreRejectReason::DuplicateCredentialPath,
            "duplicate_credential_path",
        ),
    ];
    for (reason, code) in all_store_reasons {
        assert_eq!(reason.as_str(), code);
        assert_eq!(reason.to_string(), code);
    }
}

#[test]
fn canonical_evidence_barrier_enforces_frontier_and_custody_gate_oracle() {
    let exact_tie = EvidenceBarrierObservation {
        authority_match: true,
        origin_enrolled: true,
        observed_gaps: 0,
        truncated: false,
        required_record_id: 1,
        canonical_frontier: 1,
        projection_frontier: 1,
    };
    let tie_verdict = CanonicalEvidenceBarrier::verify(&exact_tie);
    assert_eq!(tie_verdict, verify_evidence_barrier(&exact_tie));
    assert_eq!(
        tie_verdict,
        EvidenceBarrierVerdict {
            checkable: true,
            assessment: Assessment::Satisfied,
            reject_reason: None,
            required_record_id: 1,
            canonical_frontier: 1,
            projection_frontier: 1,
        }
    );

    let ahead = EvidenceBarrierObservation {
        required_record_id: 42,
        canonical_frontier: 50,
        projection_frontier: 64,
        ..exact_tie
    };
    let ahead_verdict = verify_evidence_barrier(&ahead);
    assert!(ahead_verdict.checkable);
    assert_eq!(ahead_verdict.assessment, Assessment::Satisfied);
    assert_eq!(ahead_verdict.reject_reason, None);
    assert_eq!(ahead_verdict.required_record_id, 42);
    assert_eq!(ahead_verdict.canonical_frontier, 50);
    assert_eq!(ahead_verdict.projection_frontier, 64);

    // Every fail-closed rejection arm (`SM-O11Y-001` tests `observed_gaps == 1`).
    let cases = [
        (
            EvidenceBarrierObservation {
                authority_match: false,
                ..ahead
            },
            EvidenceBarrierRejectReason::AuthorityMismatch,
            "authority_mismatch",
        ),
        (
            EvidenceBarrierObservation {
                origin_enrolled: false,
                ..ahead
            },
            EvidenceBarrierRejectReason::OriginUnenrolled,
            "origin_unenrolled",
        ),
        (
            EvidenceBarrierObservation {
                required_record_id: 0,
                ..ahead
            },
            EvidenceBarrierRejectReason::ZeroRequiredRecordId,
            "zero_required_record_id",
        ),
        (
            EvidenceBarrierObservation {
                observed_gaps: 1,
                ..ahead
            },
            EvidenceBarrierRejectReason::ObservedGapsPresent,
            "observed_gaps_present",
        ),
        (
            EvidenceBarrierObservation {
                truncated: true,
                ..ahead
            },
            EvidenceBarrierRejectReason::TruncatedCoverage,
            "truncated_coverage",
        ),
        (
            EvidenceBarrierObservation {
                canonical_frontier: 41,
                projection_frontier: 100,
                ..ahead
            },
            EvidenceBarrierRejectReason::CanonicalBehindReceipt,
            "canonical_behind_receipt",
        ),
        (
            EvidenceBarrierObservation {
                canonical_frontier: 50,
                projection_frontier: 49,
                ..ahead
            },
            EvidenceBarrierRejectReason::ProjectionBehindCanonical,
            "projection_behind_canonical",
        ),
    ];

    for (obs, expected_reason, code) in cases {
        let verdict = CanonicalEvidenceBarrier::verify(&obs);
        assert!(!verdict.checkable);
        assert_eq!(verdict.assessment, Assessment::Variance(Variance::Broken));
        assert_eq!(verdict.reject_reason, Some(expected_reason));
        assert_eq!(verdict.required_record_id, obs.required_record_id);
        assert_eq!(verdict.canonical_frontier, obs.canonical_frontier);
        assert_eq!(verdict.projection_frontier, obs.projection_frontier);
        assert_eq!(expected_reason.as_str(), code);
        assert_eq!(expected_reason.to_string(), code);
    }
}
