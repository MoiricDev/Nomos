//! Frozen black-box oracle for the 1:1 programmatic capability facade (`nomos-app::capabilities`, ADR 0040).

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use nomos_app::capabilities::{
    advance_edge_silicon_governor, advance_silicon_governor, assess_lease_staleness,
    check_gguf_v3_alignment, compare_clock_stamps, compute_retry_delay, derive_mesh_ula,
    derive_request_id, evaluate_budget_admission, evaluate_cold_slab_admission,
    evaluate_dataplane_fs, evaluate_many_body_interference, evaluate_megakernel_occupancy,
    evaluate_mesh_endpoint_admission, evaluate_moiric_ratchet_custody,
    evaluate_observability_evidence_barrier, evaluate_silicon_preflight, evaluate_sovereign_seam,
    evaluate_three_pipe_expert_admission, plan_cloud_observability_store, schedule_halda_edge,
    schedule_halda_three_tier, step_machine, step_offload_machine, validate_store_path,
};
use nomos_core::assessment::{Assessment, MetadataField, Reason, Variance};
use nomos_core::dataplane::{
    BTRFS_SUPER_MAGIC, ColdSlabBudget, ColdSlabError, ColdSlabWorkload, DataplaneFsAssessment,
    DataplaneFsVariance, DataplaneStorageRole, EXT4_SUPER_MAGIC, G15_NVME_ODIRECT_MIB_PER_S,
    G15_USABLE_RAM_BYTES, G15_VRAM_BUDGET_BYTES, GGUF_MAGIC, GGUF_V3_VERSION, GgufAlignmentError,
    GgufV3Layout, HALDA_MAX_T1_HOT_EXPERTS, HALDA_MIB_BYTES, HaldaLayerSpec, HaldaLinkKind,
    HaldaNodeSpec, HaldaPlacementConfig, HaldaThreeTierBudget, HaldaThreeTierError,
    HaldaThreeTierWorkload, SeamActionKind, SeamEndpointObservation, SeamPlanError,
    SeamVarianceReason, SmuClockFrame, SocketProbeStatus, SovereignSeamAssessment,
    SovereignServiceRole, THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES, ThreePipeAdmissionError,
    ThreePipeBudget, ThreePipeExpertPlacement,
};
use nomos_core::governor::silicon::{
    BindAddressClass, CLOCK_FLOOR_RATCHET_STEP_MHZ, CowsTreeKernel,
    EXPECTED_PHYSICAL_RAM_8GIB_BYTES, EdgeSiliconGovernor, EdgeSiliconGovernorConfig,
    EdgeSiliconSample, GpuComputeClass, HardwareLockoutObservation, HostCpuMicroarch,
    MAX_COWS_TREE_DEPTH, MESH_CREDENTIAL_MODE_READ_ONLY, MESH_MIN_TOKEN_ENTROPY_BYTES,
    MESH_MIN_VRAM_FREE_MIB, ManyBodyInterferenceObservation, ManyBodyRejectReason,
    MegakernelDoorbellMode, MegakernelLaunchSpec, MegakernelRejectReason, MeshEndpointObservation,
    MeshEndpointRejectReason, MoiricRatchetCustodyObservation, MoiricRatchetRejectReason,
    NonTemporalStreamOp, PollerSchedulingPolicy, RATCHET_MAX_EVAL_NLL_DELTA_MICRO_NATS,
    RATCHET_MIN_VRAM_FREE_SERVING_MIB, RYZEN_SMU_PM_TABLE_VERSION_CEZANNE, RealmExposureScope,
    RecommendedTensorMode, SM86_MAX_ACTIVE_BLOCKS_PER_SM, SM86_MAX_PERSISTENT_BLOCKS,
    SM86_SM_COUNT, SiliconGovernor, SiliconGovernorConfig, SiliconHealthSignal,
    SiliconHealthStatus, SiliconPhase, SiliconSample, TensorPrecisionMode,
};
use nomos_core::lease::Lease;
use nomos_core::mesh::address::MESH_ULA_CIDR;
use nomos_core::nix::store_path::StorePathError;
use nomos_core::observability_store::{
    EvidenceBarrierObservation, EvidenceBarrierRejectReason, ObservabilityStoreProfile,
    ObservabilityStoreRejectReason, SpindleOriginSpec, SpotTerminationAction,
};
use nomos_core::observation::CollectionFailure;
use nomos_core::offload::budget::{BudgetDecision, BudgetRejectReason, BudgetSnapshot};
use nomos_core::offload::fsm::{
    ClockReading, Event, OffloadEffect, OffloadInput, OffloadMachine, OffloadState, State,
};
use nomos_core::resource::Digest;
use nomos_core::retry::RetryPolicy;
use nomos_core::time::ClockStamp;

#[test]
fn machine_clock_lease_budget_retry_and_request_id_facades_enforce_domain_invariants() {
    // 1. machine-driver
    let initial = OffloadState::new(None);
    let input = OffloadInput::Event {
        event: Event::BudgetAdmitted,
        now: ClockReading {
            boot_id_hash: 1,
            boottime_ns: 100,
            wall_epoch_secs: 1_700_000_000,
        },
    };
    let generic_decision = step_machine::<OffloadMachine>(&initial, input);
    let offload_decision = step_offload_machine(&initial, input);
    assert_eq!(generic_decision, offload_decision);
    assert_eq!(offload_decision.state.state, State::Admitted);
    assert_eq!(
        offload_decision.effects,
        vec![
            OffloadEffect::PersistState,
            OffloadEffect::ProvisionInstance {
                zone: "us-central1-a"
            }
        ]
    );

    // 2. clock-stamp
    let boot_a = Digest::from_bytes([1u8; 32]);
    let boot_b = Digest::from_bytes([2u8; 32]);
    let earlier = ClockStamp {
        boot_id_hash: boot_a,
        boottime_ns: 10_000_000_000,
        wall_epoch_secs: 1_700_000_000,
    };
    let later = ClockStamp {
        boot_id_hash: boot_a,
        boottime_ns: 15_000_000_000,
        wall_epoch_secs: 1_700_000_005,
    };
    let deadline = ClockStamp {
        boot_id_hash: boot_a,
        boottime_ns: 20_000_000_000,
        wall_epoch_secs: 1_700_000_010,
    };
    let cmp_ok = compare_clock_stamps(earlier, later, Some(deadline));
    assert!(!cmp_ok.rebooted);
    assert_eq!(cmp_ok.elapsed_boottime_ns, Some(5_000_000_000));
    assert!(!cmp_ok.deadline_expired);

    let after_reboot = ClockStamp {
        boot_id_hash: boot_b,
        boottime_ns: 1_000_000_000,
        wall_epoch_secs: 1_700_000_001,
    };
    let cmp_reboot = compare_clock_stamps(earlier, after_reboot, Some(deadline));
    assert!(cmp_reboot.rebooted);
    assert_eq!(cmp_reboot.elapsed_boottime_ns, None);
    assert!(cmp_reboot.deadline_expired);

    // 3. lease-staleness
    let lease = Lease {
        id: "lease-01".to_owned(),
        owner: "job-01".to_owned(),
        generation: 7,
        expires: deadline,
        reserved_micro_usd: 150_000,
    };
    let active_lease = assess_lease_staleness(&lease, later);
    assert_eq!(active_lease.lease_id, "lease-01");
    assert_eq!(active_lease.owner, "job-01");
    assert_eq!(active_lease.generation, 7);
    assert_eq!(active_lease.reserved_micro_usd, 150_000);
    assert!(!active_lease.stale);
    assert!(!active_lease.rebooted);

    let rebooted_lease = assess_lease_staleness(&lease, after_reboot);
    assert!(rebooted_lease.stale);
    assert!(rebooted_lease.rebooted);

    // 4. budget-admission
    let clean_budget = BudgetSnapshot {
        fixed_overhead_uusd: 9_000_000,
        month_spot_spent_uusd: 0,
        month_reserved_uusd: 0,
        today_spent_uusd: 0,
        today_reserved_uusd: 0,
        suspect_unreaped_count: 0,
        active_lease_count: 0,
    };
    assert!(matches!(
        evaluate_budget_admission(&clean_budget, 200_000, 15),
        BudgetDecision::Admit {
            worst_case_uusd: 200_000,
            ..
        }
    ));
    let suspect_budget = BudgetSnapshot {
        suspect_unreaped_count: 1,
        ..clean_budget
    };
    assert_eq!(
        evaluate_budget_admission(&suspect_budget, 100_000, 15),
        BudgetDecision::Reject(BudgetRejectReason::SuspectUnreaped)
    );

    // 5. retry-policy
    let policy = RetryPolicy::new(100, 500, 3, 0);
    let seed = Digest::from_bytes([0x5au8; 32]);
    let retry_ok = compute_retry_delay(policy, 1, seed);
    assert!(retry_ok.can_retry);
    assert_eq!(retry_ok.delay_ms, Some(200));
    let retry_done = compute_retry_delay(policy, 3, seed);
    assert!(!retry_done.can_retry);
    assert_eq!(retry_done.delay_ms, None);

    // 6. request-id
    let req_id = derive_request_id(Digest::from_bytes([0u8; 32]));
    assert_ne!(req_id.bytes, [0u8; 16]);
    assert_eq!(req_id.uuid_like.len(), 36);
    assert_eq!(&req_id.uuid_like[14..15], "5");
}

#[test]
fn mesh_nix_dataplane_seam_halda_and_silicon_facades_enforce_domain_invariants() {
    // 7. mesh-ula
    let ula = derive_mesh_ula("g15-01", 2, Digest::from_bytes([0xab; 32]));
    assert_eq!(ula.node_id, "g15-01");
    assert_eq!(ula.site_id, 2);
    assert_eq!(ula.ula_prefix_cidr, MESH_ULA_CIDR);
    assert!(ula.ipv6_text.starts_with("fd4e:6f6d:6f73:2:"));

    // 8. nix-store-path
    let valid_path = "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-nomos-cell.drv";
    let parsed = validate_store_path(valid_path).expect("valid full store path");
    assert_eq!(parsed.hash, "0123456789abcdfghijklmnpqrsvwxyz");
    assert_eq!(parsed.name, "nomos-cell.drv");
    assert_eq!(parsed.canonical_path, valid_path);
    assert_eq!(
        validate_store_path("0123456789abcdfghijklmnpqrsvwxyz-nomos-cell")
            .expect("valid bare basename")
            .name,
        "nomos-cell"
    );
    assert_eq!(
        validate_store_path("/etc/passwd"),
        Err(StorePathError::MissingStorePrefix)
    );

    // 9. inference-dataplane
    assert_eq!(
        evaluate_dataplane_fs(
            EXT4_SUPER_MAGIC,
            false,
            DataplaneStorageRole::DirectWeightStream
        ),
        DataplaneFsAssessment::Satisfied
    );
    assert_eq!(
        evaluate_dataplane_fs(
            BTRFS_SUPER_MAGIC,
            false,
            DataplaneStorageRole::DirectWeightStream
        ),
        DataplaneFsAssessment::Variance(DataplaneFsVariance::CowChecksumsAndLbaDrift)
    );
    assert_eq!(
        evaluate_dataplane_fs(0, false, DataplaneStorageRole::DirectWeightStream),
        DataplaneFsAssessment::Indeterminate
    );
    let gguf_ok = check_gguf_v3_alignment(
        GgufV3Layout {
            magic: GGUF_MAGIC,
            version: GGUF_V3_VERSION,
            alignment: 4096,
            data_offset: 8192,
        },
        &[0, 4096, 12288],
    );
    assert_eq!(gguf_ok, Ok(3));
    assert_eq!(
        check_gguf_v3_alignment(
            GgufV3Layout {
                magic: GGUF_MAGIC,
                version: GGUF_V3_VERSION,
                alignment: 4096,
                data_offset: 4096,
            },
            &[0, 512],
        ),
        Err(GgufAlignmentError::UnalignedTensorOffset {
            index: 1,
            offset: 512
        })
    );

    // 10. sovereign-service-seam
    let seam_report = evaluate_sovereign_seam(&[
        SeamEndpointObservation {
            role: SovereignServiceRole::Milieu,
            socket_path: "/run/milieu/gateway.sock",
            dev_ingress_addr: Some("127.0.0.1:7420"),
            probe: SocketProbeStatus::Absent,
        },
        SeamEndpointObservation {
            role: SovereignServiceRole::Spindle,
            socket_path: "/run/nomos/spindle.sock",
            dev_ingress_addr: Some("127.0.0.1:9100"),
            probe: SocketProbeStatus::Absent,
        },
        SeamEndpointObservation {
            role: SovereignServiceRole::Acumen,
            socket_path: "/run/nomos/acumen.sock",
            dev_ingress_addr: None,
            probe: SocketProbeStatus::Reachable,
        },
    ]);
    assert_eq!(
        seam_report.assessment,
        SovereignSeamAssessment::Variance(SeamVarianceReason::EndpointAbsent(
            SovereignServiceRole::Milieu
        ))
    );
    assert_eq!(
        seam_report.wiring_plan.expect("wiring plan").as_slice(),
        &[SeamActionKind::ProvisionSpindle, SeamActionKind::WireMilieu]
    );
    let bad_seam = evaluate_sovereign_seam(&[
        SeamEndpointObservation {
            role: SovereignServiceRole::Spindle,
            socket_path: "/tmp/spindle.sock",
            dev_ingress_addr: None,
            probe: SocketProbeStatus::Reachable,
        },
        SeamEndpointObservation {
            role: SovereignServiceRole::Acumen,
            socket_path: "/run/nomos/acumen.sock",
            dev_ingress_addr: None,
            probe: SocketProbeStatus::Reachable,
        },
    ]);
    assert_eq!(
        bad_seam.wiring_plan,
        Err(SeamPlanError::BoundaryViolation(
            SeamVarianceReason::EphemeralOrInvalidSocketPath(SovereignServiceRole::Spindle)
        ))
    );

    // 11. halda-edge-placement
    let budget = HaldaThreeTierBudget {
        t0_vram_budget_bytes: G15_VRAM_BUDGET_BYTES,
        t1_ram_budget_bytes: G15_USABLE_RAM_BYTES,
        t1_os_headroom_bytes: 1_536 * HALDA_MIB_BYTES,
        t2_nvme_budget_bytes: 64 * 1_024 * HALDA_MIB_BYTES,
        nvme_odirect_mib_per_s: G15_NVME_ODIRECT_MIB_PER_S,
        nvme_base_latency_us: 120,
        layer0_1_gpu_compute_us: 2_500,
    };
    let workload = HaldaThreeTierWorkload {
        t0_trunk_and_attention_bytes: 2_400 * HALDA_MIB_BYTES,
        t0_mtp_head_bytes: 256 * HALDA_MIB_BYTES,
        t0_hot_experts_bytes: 512 * HALDA_MIB_BYTES,
        t1_expert_pool_bytes: 4_096 * HALDA_MIB_BYTES,
        t1_expert_count: 32,
        t2_engram_slab_bytes: 4_096 * HALDA_MIB_BYTES,
        t2_cold_experts_bytes: 2_048 * HALDA_MIB_BYTES,
        engram_vram_bytes: 0,
        engram_ram_bytes: 0,
        engram_step0_read_bytes: 2 * HALDA_MIB_BYTES,
    };
    let plan = schedule_halda_three_tier(budget, workload).expect("3-tier plan");
    assert_eq!(plan.engram_vram_bytes, 0);
    assert_eq!(plan.engram_ram_bytes, 0);
    assert!(plan.step0_engram_prefetch_us < u64::from(budget.layer0_1_gpu_compute_us));

    let leaked = HaldaThreeTierWorkload {
        engram_vram_bytes: 4096,
        ..workload
    };
    assert_eq!(
        schedule_halda_three_tier(budget, leaked),
        Err(HaldaThreeTierError::EngramNotTier2Only {
            vram_bytes: 4096,
            ram_bytes: 0
        })
    );

    let edge_plan = schedule_halda_edge(
        &[HaldaNodeSpec {
            node_id: 1,
            ram_budget_bytes: 4_096 * HALDA_MIB_BYTES,
            link_kind: HaldaLinkKind::LocalPcie,
            rtt_us: 10,
            bandwidth_mb_per_s: 6_000,
            psi_some_bps: 100,
            psi_yield_threshold_bps: 2_000,
            compute_us_per_mib: 50,
        }],
        &[HaldaLayerSpec {
            layer_idx: 0,
            weight_bytes: 256 * HALDA_MIB_BYTES,
            activation_bytes: 65_536,
        }],
        HaldaPlacementConfig {
            max_stage_rtt_us: 1_500,
        },
    )
    .expect("edge plan");
    assert_eq!(edge_plan.total_layers_placed, 1);

    // 12. silicon-governor
    let preflight_ok = evaluate_silicon_preflight(&HardwareLockoutObservation {
        gpu_class: GpuComputeClass::GeForceAmpereSm86,
        requested_precision: TensorPrecisionMode::Int8AccumInt32,
        bar1_aperture_bytes: Some(G15_VRAM_BUDGET_BYTES),
        total_vram_bytes: Some(G15_VRAM_BUDGET_BYTES),
        installed_physical_ram_bytes: EXPECTED_PHYSICAL_RAM_8GIB_BYTES,
        usable_os_ram_bytes: Some(G15_USABLE_RAM_BYTES),
        max_tolerated_bios_reserved_bytes: 512 * HALDA_MIB_BYTES,
        amd_pstate_epp: Some("performance"),
    });
    assert!(preflight_ok.admitted_for_inference);
    assert_eq!(preflight_ok.assessment, Assessment::Satisfied);
    assert_eq!(
        preflight_ok.recommended_precision,
        RecommendedTensorMode::KeepRequested
    );

    let preflight_indet = evaluate_silicon_preflight(&HardwareLockoutObservation {
        gpu_class: GpuComputeClass::GeForceAmpereSm86,
        requested_precision: TensorPrecisionMode::Fp16AccumFp32,
        bar1_aperture_bytes: None,
        total_vram_bytes: Some(G15_VRAM_BUDGET_BYTES),
        installed_physical_ram_bytes: EXPECTED_PHYSICAL_RAM_8GIB_BYTES,
        usable_os_ram_bytes: Some(G15_USABLE_RAM_BYTES),
        max_tolerated_bios_reserved_bytes: 512 * HALDA_MIB_BYTES,
        amd_pstate_epp: Some("performance"),
    });
    assert!(!preflight_indet.admitted_for_inference);
    assert_eq!(
        preflight_indet.assessment,
        Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
    );

    let mut gov = SiliconGovernor::new(SiliconGovernorConfig::default());
    let base_floor = gov.sm_clock_floor_mhz();
    let fault_dec = advance_silicon_governor(
        &mut gov,
        &SiliconSample {
            requested_phase: SiliconPhase::HybridMoE,
            smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
            smu_clocks: Some(SmuClockFrame {
                fclk_mhz: 1600,
                uclk_mhz: 1600,
                mclk_mhz: 1600,
                socclk_mhz: 1200,
            }),
            observed_sm_clock_mhz: Some(1350),
            health_signal: SiliconHealthSignal::AbftBitFlip,
        },
    );
    assert_eq!(fault_dec.health_status, SiliconHealthStatus::Ratcheted);
    assert_eq!(
        fault_dec.directive.sm_clock_floor_mhz,
        base_floor + CLOCK_FLOOR_RATCHET_STEP_MHZ
    );
    assert_eq!(fault_dec.assessment, Assessment::Variance(Variance::Broken));
}

#[test]
fn post_von_neumann_cold_slab_megakernel_and_edge_governor_facades_enforce_invariants() {
    // 13. cold-slab-admission
    let budget = ColdSlabBudget {
        three_tier: HaldaThreeTierBudget {
            t0_vram_budget_bytes: G15_VRAM_BUDGET_BYTES,
            t1_ram_budget_bytes: G15_USABLE_RAM_BYTES,
            t1_os_headroom_bytes: 1_024 * HALDA_MIB_BYTES,
            t2_nvme_budget_bytes: 64 * 1_024 * HALDA_MIB_BYTES,
            nvme_odirect_mib_per_s: G15_NVME_ODIRECT_MIB_PER_S,
            nvme_base_latency_us: 80,
            layer0_1_gpu_compute_us: 800,
        },
        t1_max_hot_experts: HALDA_MAX_T1_HOT_EXPERTS,
        t1_zram_isolated: true,
        les_mtp_overlap_window_us: 1_200,
    };
    let workload = ColdSlabWorkload {
        t0_trunk_and_attention_bytes: 2_800 * HALDA_MIB_BYTES,
        t0_mtp_head_bytes: 384 * HALDA_MIB_BYTES,
        t0_hot_experts_bytes: 512 * HALDA_MIB_BYTES,
        t1_hot_expert_pool_bytes: 5_120 * HALDA_MIB_BYTES,
        t1_hot_expert_count: 128,
        zram_weight_spill_bytes: 0,
        t2_sgntegrm_bytes: 16_384 * HALDA_MIB_BYTES,
        t2_skill_engram_bytes: 2_048 * HALDA_MIB_BYTES,
        t2_sgntmoe_cold_bytes: 12_288 * HALDA_MIB_BYTES,
        engram_vram_bytes: 0,
        engram_ram_bytes: 0,
        engram_step0_read_bytes: 65_536,
        cold_expert_prefetch_bytes: 2 * HALDA_MIB_BYTES,
    };
    let cold_ok = evaluate_cold_slab_admission(budget, workload).expect("cold slab admitted");
    assert_eq!(cold_ok.zram_weight_spill_bytes, 0);
    assert_eq!(cold_ok.cold_expert_prefetch_us, 676);
    assert_eq!(cold_ok.les_mtp_prefetch_slack_us, 524);
    assert_eq!(
        evaluate_cold_slab_admission(
            ColdSlabBudget {
                t1_zram_isolated: false,
                ..budget
            },
            workload,
        ),
        Err(ColdSlabError::ZramIsolationViolated {
            zram_isolated: false,
            zram_weight_spill_bytes: 0,
        })
    );

    // 14. megakernel-occupancy-guard
    let mega_ok = evaluate_megakernel_occupancy(&MegakernelLaunchSpec {
        gpu_class: GpuComputeClass::GeForceAmpereSm86,
        sm_count: SM86_SM_COUNT,
        max_active_blocks_per_sm: SM86_MAX_ACTIVE_BLOCKS_PER_SM,
        requested_blocks: SM86_MAX_PERSISTENT_BLOCKS,
        doorbell_mode: MegakernelDoorbellMode::AsymmetricDoorbellOnly,
    });
    assert!(mega_ok.admitted);
    assert_eq!(mega_ok.assessment, Assessment::Satisfied);
    assert_eq!(mega_ok.max_concurrent_blocks, 320);

    let mega_deadlock = evaluate_megakernel_occupancy(&MegakernelLaunchSpec {
        gpu_class: GpuComputeClass::GeForceAmpereSm86,
        sm_count: SM86_SM_COUNT,
        max_active_blocks_per_sm: SM86_MAX_ACTIVE_BLOCKS_PER_SM,
        requested_blocks: 321,
        doorbell_mode: MegakernelDoorbellMode::AsymmetricDoorbellOnly,
    });
    assert!(!mega_deadlock.admitted);
    assert_eq!(
        mega_deadlock.reject_reason,
        Some(MegakernelRejectReason::OccupancyDeadlockRisk)
    );

    // 15. edge-silicon-governor
    let mut edge_gov = EdgeSiliconGovernor::new(EdgeSiliconGovernorConfig::default());
    let edge_ok = advance_edge_silicon_governor(
        &mut edge_gov,
        &EdgeSiliconSample {
            silicon: SiliconSample {
                requested_phase: SiliconPhase::DecodeKnee,
                smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
                smu_clocks: Some(SmuClockFrame {
                    fclk_mhz: 1_600,
                    uclk_mhz: 1_600,
                    mclk_mhz: 1_600,
                    socclk_mhz: 1_200,
                }),
                observed_sm_clock_mhz: Some(1_350),
                health_signal: SiliconHealthSignal::Healthy,
            },
            amd_pstate_epp: Some("performance"),
            poller_scheduling: Some(PollerSchedulingPolicy::SchedFifo { priority: 60 }),
        },
    );
    assert!(edge_ok.admitted);
    assert_eq!(edge_ok.assessment, Assessment::Satisfied);
    assert_eq!(
        edge_ok.silicon_decision.directive.target_sm_clock_mhz,
        1_350
    );

    let edge_rej = advance_edge_silicon_governor(
        &mut edge_gov,
        &EdgeSiliconSample {
            silicon: SiliconSample {
                requested_phase: SiliconPhase::Prefill,
                smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
                smu_clocks: Some(SmuClockFrame {
                    fclk_mhz: 1_600,
                    uclk_mhz: 1_600,
                    mclk_mhz: 1_600,
                    socclk_mhz: 1_200,
                }),
                observed_sm_clock_mhz: Some(1_695),
                health_signal: SiliconHealthSignal::Healthy,
            },
            amd_pstate_epp: Some("performance"),
            poller_scheduling: Some(PollerSchedulingPolicy::SchedOther),
        },
    );
    assert!(!edge_rej.admitted);
    assert!(!edge_rej.poller_sched_fifo_admitted);
    assert_eq!(
        edge_rej.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
}

#[test]
fn many_body_interference_and_three_pipe_admission_facades_enforce_invariants() {
    // 16. many-body-interference-guard
    let ok_obs = ManyBodyInterferenceObservation {
        dram_channels: Some(1),
        cpu_microarch: Some(HostCpuMicroarch::AmdZen3),
        lsf_stream_op: Some(NonTemporalStreamOp::Vmovntdqa),
        lsf_enabled: true,
        rcl_enabled: true,
        cows_enabled: true,
        cows_kernel: Some(CowsTreeKernel::Fp32BushyTreeWy),
        cows_max_tree_depth: Some(MAX_COWS_TREE_DEPTH),
        lar_enabled: true,
    };
    let ok_rep = evaluate_many_body_interference(&ok_obs);
    assert!(ok_rep.admitted);
    assert_eq!(ok_rep.assessment, Assessment::Satisfied);
    assert!(ok_rep.lsf_valid);
    assert!(ok_rep.cows_valid);

    let collapse_rep = evaluate_many_body_interference(&ManyBodyInterferenceObservation {
        lsf_enabled: false,
        lsf_stream_op: None,
        ..ok_obs
    });
    assert!(!collapse_rep.admitted);
    assert_eq!(
        collapse_rep.assessment,
        Assessment::Variance(Variance::Broken)
    );
    assert_eq!(
        collapse_rep.reject_reason,
        Some(ManyBodyRejectReason::SingleChannelManyBodyCollapse)
    );

    let indet_rep = evaluate_many_body_interference(&ManyBodyInterferenceObservation {
        dram_channels: None,
        ..ok_obs
    });
    assert!(!indet_rep.admitted);
    assert_eq!(
        indet_rep.assessment,
        Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
    );

    // 17. three-pipe-expert-admission
    let budget = ThreePipeBudget {
        t0_vram_budget_bytes: G15_VRAM_BUDGET_BYTES,
        t0_min_vram_headroom_bytes: THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES,
        t1_ram_budget_bytes: G15_USABLE_RAM_BYTES,
        t1_os_headroom_bytes: 1_024 * HALDA_MIB_BYTES,
        t2_nvme_budget_bytes: 64 * 1_024 * HALDA_MIB_BYTES,
    };
    let placement = ThreePipeExpertPlacement {
        num_moe_layers: 40,
        total_experts_per_layer: 256,
        t0_vram_experts: 48,
        t1_ram_experts: 96,
        t2_nvme_experts: 112,
        t0_trunk_bytes: 1_500 * HALDA_MIB_BYTES,
        t0_mtp_bytes: 256 * HALDA_MIB_BYTES,
        t0_state_bytes: 128 * HALDA_MIB_BYTES,
        t0_kv_bytes: 256 * HALDA_MIB_BYTES,
        t0_expert_bytes: 768 * 1_024,
        t1_expert_bytes: HALDA_MIB_BYTES,
        t2_nvme_slab_bytes_per_expert: HALDA_MIB_BYTES,
        t2_nvme_slab_offset_bytes: 4_096,
    };
    let admitted = evaluate_three_pipe_expert_admission(&budget, &placement)
        .expect("three-pipe placement admitted");
    assert_eq!(admitted.total_experts, 10_240);
    assert_eq!(admitted.t0_vram_free_bytes, 516 * HALDA_MIB_BYTES);

    assert_eq!(
        evaluate_three_pipe_expert_admission(
            &budget,
            &ThreePipeExpertPlacement {
                t2_nvme_experts: 111,
                ..placement
            }
        ),
        Err(ThreePipeAdmissionError::ExpertPartitionMismatch {
            partitioned_experts: 255,
            total_experts_per_layer: 256,
        })
    );
}

#[test]
fn mesh_endpoint_admission_facade_enforces_invariants() {
    // 18. mesh-endpoint-admission (ADR 0043, ADR 0045)
    let mesh_ok = evaluate_mesh_endpoint_admission(&MeshEndpointObservation {
        bind_address: Some(IpAddr::V6(
            "fd4e:6f6d:6f73:1::2".parse().expect("valid wg-nomos ula"),
        )),
        credential_mode_octal: Some(MESH_CREDENTIAL_MODE_READ_ONLY),
        token_entropy_bytes: Some(MESH_MIN_TOKEN_ENTROPY_BYTES),
        token_passed_via_cli_argv: Some(false),
        idle_unload_secs: Some(300),
        vram_free_mib: Some(MESH_MIN_VRAM_FREE_MIB),
        parked_vram_used_mib: None,
    });
    assert!(mesh_ok.admitted);
    assert_eq!(mesh_ok.assessment, Assessment::Satisfied);
    assert_eq!(
        mesh_ok.address_class,
        Some(BindAddressClass::PrivateEncryptedMesh)
    );
    assert!(mesh_ok.auth_required);
    assert!(mesh_ok.auth_valid);
    assert!(mesh_ok.idle_unload_valid);
    assert!(mesh_ok.vram_ready);
    assert_eq!(mesh_ok.reject_reason, None);

    let cgnat_rej = evaluate_mesh_endpoint_admission(&MeshEndpointObservation {
        bind_address: Some(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))),
        credential_mode_octal: Some(MESH_CREDENTIAL_MODE_READ_ONLY),
        token_entropy_bytes: Some(MESH_MIN_TOKEN_ENTROPY_BYTES),
        token_passed_via_cli_argv: Some(false),
        idle_unload_secs: Some(300),
        vram_free_mib: Some(MESH_MIN_VRAM_FREE_MIB),
        parked_vram_used_mib: None,
    });
    assert!(!cgnat_rej.admitted);
    assert_eq!(cgnat_rej.assessment, Assessment::Variance(Variance::Broken));
    assert_eq!(
        cgnat_rej.address_class,
        Some(BindAddressClass::UnapprovedExposure)
    );
    assert_eq!(
        cgnat_rej.reject_reason,
        Some(MeshEndpointRejectReason::UnapprovedBindExposure)
    );

    let loopback_parked = evaluate_mesh_endpoint_admission(&MeshEndpointObservation {
        bind_address: Some(IpAddr::V6(Ipv6Addr::LOCALHOST)),
        credential_mode_octal: None,
        token_entropy_bytes: None,
        token_passed_via_cli_argv: None,
        idle_unload_secs: Some(30),
        vram_free_mib: None,
        parked_vram_used_mib: Some(0),
    });
    assert!(loopback_parked.admitted);
    assert_eq!(loopback_parked.assessment, Assessment::Satisfied);
    assert_eq!(
        loopback_parked.address_class,
        Some(BindAddressClass::Loopback)
    );

    let wildcard = evaluate_mesh_endpoint_admission(&MeshEndpointObservation {
        bind_address: Some(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
        credential_mode_octal: Some(0o400),
        token_entropy_bytes: Some(64),
        token_passed_via_cli_argv: Some(false),
        idle_unload_secs: Some(300),
        vram_free_mib: Some(1024),
        parked_vram_used_mib: None,
    });
    assert!(!wildcard.admitted);
    assert_eq!(wildcard.assessment, Assessment::Variance(Variance::Broken));
    assert_eq!(
        wildcard.reject_reason,
        Some(MeshEndpointRejectReason::WildcardBindForbidden)
    );

    let unsafe_mode = evaluate_mesh_endpoint_admission(&MeshEndpointObservation {
        bind_address: Some(IpAddr::V6("fd4e:6f6d:6f73:1::2".parse().expect("ula"))),
        credential_mode_octal: Some(0o644),
        token_entropy_bytes: Some(32),
        token_passed_via_cli_argv: Some(false),
        idle_unload_secs: Some(300),
        vram_free_mib: Some(256),
        parked_vram_used_mib: None,
    });
    assert!(!unsafe_mode.admitted);
    assert_eq!(
        unsafe_mode.assessment,
        Assessment::Variance(Variance::MetadataDiffers(MetadataField::Mode))
    );
    assert_eq!(
        unsafe_mode.reject_reason,
        Some(MeshEndpointRejectReason::UnsafeCredentialMode)
    );

    let missing = evaluate_mesh_endpoint_admission(&MeshEndpointObservation {
        bind_address: Some(IpAddr::V4(Ipv4Addr::new(10, 77, 0, 2))),
        credential_mode_octal: None,
        token_entropy_bytes: Some(32),
        token_passed_via_cli_argv: Some(false),
        idle_unload_secs: Some(300),
        vram_free_mib: Some(256),
        parked_vram_used_mib: None,
    });
    assert!(!missing.admitted);
    assert_eq!(
        missing.assessment,
        Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
    );
    assert_eq!(
        missing.reject_reason,
        Some(MeshEndpointRejectReason::MissingTelemetry)
    );
}

#[test]
fn moiric_ratchet_and_realm_custody_facade_enforces_invariants() {
    // 19. moiric-ratchet-and-realm-custody (ADR 0044)
    let ok_obs = MoiricRatchetCustodyObservation {
        incumbent_ns_per_tok: Some(20_000_000),
        candidate_ns_per_tok: Some(19_800_000),
        incumbent_dual_rail_uj_per_task: Some(1_000_000),
        candidate_dual_rail_uj_per_task: Some(990_000),
        eval_nll_delta_micro_nats: Some(RATCHET_MAX_EVAL_NLL_DELTA_MICRO_NATS),
        vram_free_serving_mib: Some(RATCHET_MIN_VRAM_FREE_SERVING_MIB),
        vram_idle_parked_mib: Some(0),
        unpinned_power_verified: Some(true),
        realm_exposure: Some(RealmExposureScope::PublicInternet),
        private_vault_fds_open: Some(0),
        public_db_readonly: Some(true),
        mutation_routes_enabled: Some(false),
        public_to_private_citations: Some(0),
    };
    let admitted = evaluate_moiric_ratchet_custody(&ok_obs);
    assert!(admitted.admitted);
    assert_eq!(admitted.assessment, Assessment::Satisfied);
    assert!(admitted.ratchet_monotonic_improvement);
    assert!(admitted.ratchet_non_regressing);
    assert!(admitted.realm_custody_verified);
    assert_eq!(admitted.reject_reason, None);

    let vault_leak = evaluate_moiric_ratchet_custody(&MoiricRatchetCustodyObservation {
        private_vault_fds_open: Some(1),
        ..ok_obs
    });
    assert!(!vault_leak.admitted);
    assert_eq!(
        vault_leak.assessment,
        Assessment::Variance(Variance::Broken)
    );
    assert_eq!(
        vault_leak.reject_reason,
        Some(MoiricRatchetRejectReason::PrivateVaultFdLeak)
    );

    let regressed = evaluate_moiric_ratchet_custody(&MoiricRatchetCustodyObservation {
        candidate_ns_per_tok: Some(20_200_000),
        ..ok_obs
    });
    assert!(!regressed.admitted);
    assert_eq!(regressed.assessment, Assessment::Variance(Variance::Broken));
    assert_eq!(
        regressed.reject_reason,
        Some(MoiricRatchetRejectReason::SiliconMetricRegressed)
    );

    let missing = evaluate_moiric_ratchet_custody(&MoiricRatchetCustodyObservation {
        unpinned_power_verified: None,
        ..ok_obs
    });
    assert!(!missing.admitted);
    assert_eq!(
        missing.assessment,
        Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
    );
    assert_eq!(
        missing.reject_reason,
        Some(MoiricRatchetRejectReason::MissingTelemetry)
    );
}

#[test]
fn observability_evidence_barrier_and_store_plan_facade_enforces_invariants() {
    // 20. observability-evidence-barrier
    let profile = ObservabilityStoreProfile {
        data_root: "/var/lib/fabrico11y".to_owned(),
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
        origins: vec![SpindleOriginSpec {
            origin_id: "blade".to_owned(),
            credential_file: "/etc/nomos/spindle/blade.tok".to_owned(),
        }],
    };
    let plan = plan_cloud_observability_store(&profile).expect("store plan");
    assert_eq!(plan.canonical_dir, "/var/lib/fabrico11y/canonical");
    assert_eq!(plan.listen_endpoint, "127.0.0.1:17440");

    let bad_store = plan_cloud_observability_store(&ObservabilityStoreProfile {
        data_root: "/tmp/fabrico11y".to_owned(),
        ..profile
    });
    assert_eq!(
        bad_store,
        Err(ObservabilityStoreRejectReason::VolatileDataRoot)
    );

    let ok_barrier = evaluate_observability_evidence_barrier(&EvidenceBarrierObservation {
        authority_match: true,
        origin_enrolled: true,
        observed_gaps: 0,
        truncated: false,
        required_record_id: 25,
        canonical_frontier: 25,
        projection_frontier: 30,
    });
    assert!(ok_barrier.checkable);
    assert_eq!(ok_barrier.assessment, Assessment::Satisfied);
    assert_eq!(ok_barrier.reject_reason, None);

    let gap_barrier = evaluate_observability_evidence_barrier(&EvidenceBarrierObservation {
        authority_match: true,
        origin_enrolled: true,
        observed_gaps: 1,
        truncated: false,
        required_record_id: 25,
        canonical_frontier: 25,
        projection_frontier: 30,
    });
    assert!(!gap_barrier.checkable);
    assert_eq!(
        gap_barrier.assessment,
        Assessment::Variance(Variance::Broken)
    );
    assert_eq!(
        gap_barrier.reject_reason,
        Some(EvidenceBarrierRejectReason::ObservedGapsPresent)
    );
}
