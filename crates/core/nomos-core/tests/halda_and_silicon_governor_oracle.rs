//! Black-box verifier oracle tests for `nomos_core::dataplane::halda` and
//! `nomos_core::governor::silicon` (ADR 0039, Slice 30).

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use nomos_core::assessment::{Assessment, MetadataField, Reason, Variance};
use nomos_core::dataplane::{
    ColdSlabAdmission, ColdSlabBudget, ColdSlabError, ColdSlabWorkload, G15_NVME_ODIRECT_MIB_PER_S,
    G15_USABLE_RAM_BYTES, G15_VRAM_BUDGET_BYTES, HALDA_ENGRAM_PAGE_BYTES, HALDA_MAX_T1_HOT_EXPERTS,
    HALDA_MIB_BYTES, HALDA_PSI_BPS_SCALE, HaldaLayerSpec, HaldaLinkKind, HaldaNodeSpec,
    HaldaPlacementConfig, HaldaPlanError, HaldaThreeTierBudget, HaldaThreeTierError,
    HaldaThreeTierWorkload, MAX_HALDA_LAYERS, MAX_HALDA_NODES, SmuClockFrame, admit_cold_slab,
    plan_halda_placement, plan_halda_three_tier,
};
use nomos_core::governor::{
    AMD_PSTATE_EPP_PERFORMANCE, BindAddressClass, CLOCK_FLOOR_RATCHET_STEP_MHZ, CowsTreeKernel,
    DEFAULT_POLLER_FIFO_MAX_PRIORITY, DEFAULT_POLLER_FIFO_MIN_PRIORITY,
    EXPECTED_PHYSICAL_RAM_8GIB_BYTES, EdgeSiliconGovernor, EdgeSiliconGovernorConfig,
    EdgeSiliconSample, G15_FABRIC_LOCK_FCLK_MHZ, G15_PREFILL_BURST_SM_CLOCK_MHZ,
    G15_STEADY_DECODE_SM_CLOCK_MHZ, GpuComputeClass, HardwareLockoutObservation,
    HardwareLockoutPreflight, HostCpuMicroarch, MAX_COWS_TREE_DEPTH,
    MESH_CREDENTIAL_MODE_READ_ONLY, MESH_CREDENTIAL_MODE_READ_WRITE, MESH_IDLE_UNLOAD_MAX_SECS,
    MESH_IDLE_UNLOAD_MIN_SECS, MESH_MIN_TOKEN_ENTROPY_BYTES, MESH_MIN_VRAM_FREE_MIB,
    ManyBodyInterferenceGuard, ManyBodyInterferenceObservation, ManyBodyRejectReason,
    MegakernelDoorbellMode, MegakernelLaunchSpec, MegakernelOccupancyGuard, MegakernelRejectReason,
    MeshEndpointAdmission, MeshEndpointObservation, MeshEndpointRejectReason,
    MoiricRatchetAndRealmCustody, MoiricRatchetCustodyObservation, MoiricRatchetRejectReason,
    NonTemporalStreamOp, PollerSchedulingPolicy, RATCHET_DEADBAND_BPS,
    RATCHET_MAX_EVAL_NLL_DELTA_MICRO_NATS, RATCHET_MIN_VRAM_FREE_SERVING_MIB,
    RYZEN_SMU_PM_TABLE_VERSION_CEZANNE, RealmExposureScope, RecommendedTensorMode,
    SCHED_FIFO_MAX_PRIORITY, SCHED_FIFO_MIN_PRIORITY, SM86_MAX_ACTIVE_BLOCKS_PER_SM,
    SM86_MAX_PERSISTENT_BLOCKS, SM86_SM_COUNT, SiliconGovernor, SiliconGovernorConfig,
    SiliconHealthSignal, SiliconHealthStatus, SiliconPhase, SiliconSample, TensorPrecisionMode,
    classify_bind_address, step_edge_silicon_governor, step_silicon_governor,
};
use nomos_core::observation::CollectionFailure;

fn g15_node(ram_gib: u64, psi_some_bps: u16) -> HaldaNodeSpec {
    HaldaNodeSpec {
        node_id: 1,
        ram_budget_bytes: ram_gib * 1024 * HALDA_MIB_BYTES,
        link_kind: HaldaLinkKind::LocalPcie,
        rtt_us: 12,
        bandwidth_mb_per_s: 12_000,
        psi_some_bps,
        psi_yield_threshold_bps: 7_500,
        compute_us_per_mib: 12,
    }
}

fn fedora_blade_node(ram_gib: u64, rtt_us: u32, psi_some_bps: u16) -> HaldaNodeSpec {
    HaldaNodeSpec {
        node_id: 2,
        ram_budget_bytes: ram_gib * 1024 * HALDA_MIB_BYTES,
        link_kind: HaldaLinkKind::Lan25GbE,
        rtt_us,
        bandwidth_mb_per_s: 290,
        psi_some_bps,
        psi_yield_threshold_bps: 2_500,
        compute_us_per_mib: 90,
    }
}

fn wg_nomos_peer_node(ram_gib: u64, rtt_us: u32, psi_some_bps: u16) -> HaldaNodeSpec {
    HaldaNodeSpec {
        node_id: 3,
        ram_budget_bytes: ram_gib * 1024 * HALDA_MIB_BYTES,
        link_kind: HaldaLinkKind::WireGuardOverlay,
        rtt_us,
        bandwidth_mb_per_s: 120,
        psi_some_bps,
        psi_yield_threshold_bps: 2_500,
        compute_us_per_mib: 110,
    }
}

fn layer(idx: u16, mib: u64, activation_bytes: u32) -> HaldaLayerSpec {
    HaldaLayerSpec {
        layer_idx: idx,
        weight_bytes: mib * HALDA_MIB_BYTES,
        activation_bytes,
    }
}

fn valid_smu(fclk_mhz: u32) -> SmuClockFrame {
    SmuClockFrame {
        fclk_mhz,
        uclk_mhz: 1600,
        mclk_mhz: 1600,
        socclk_mhz: 600,
    }
}

#[test]
fn halda_psi_yield_daily_driver_safety_oracle() {
    let config = HaldaPlacementConfig {
        max_stage_rtt_us: 2_000,
    };

    // Exact boundary: psi_some_bps == psi_yield_threshold_bps (2500) must yield fedora-blade.
    let nodes_exact = [g15_node(4, 200), fedora_blade_node(6, 250, 2_500)];
    let layers_fit_local = [layer(0, 512, 2_048), layer(1, 512, 2_048)];
    let plan = plan_halda_placement(&nodes_exact, &layers_fit_local, config)
        .expect("local g15-01 holds 1 GiB when fedora-blade yields");
    assert_eq!(plan.node_count, 2);
    assert_eq!(plan.total_layers_placed, 2);
    assert_eq!(plan.psi_yielded_nodes, 1);
    assert_eq!(plan.rtt_excluded_nodes, 0);
    assert_eq!(plan.inter_node_hops, 0);
    let allocs = plan.active_allocations();
    assert_eq!(allocs[0].node_id, 1);
    assert_eq!(allocs[0].layer_count, 2);
    assert_eq!(allocs[0].assigned_bytes, 1024 * HALDA_MIB_BYTES);
    assert!(!allocs[0].psi_yielded);
    assert_eq!(allocs[1].node_id, 2);
    assert_eq!(allocs[1].layer_count, 0);
    assert_eq!(allocs[1].assigned_bytes, 0);
    assert!(allocs[1].psi_yielded);

    // wg-nomos WireGuardOverlay nodes above max_stage_rtt_us are RTT-excluded.
    let wg_nodes = [g15_node(4, 200), wg_nomos_peer_node(8, 2_500, 100)];
    let wg_plan = plan_halda_placement(&wg_nodes, &layers_fit_local, config)
        .expect("wg-nomos peer RTT-excluded while g15-01 serves locally");
    assert_eq!(wg_plan.rtt_excluded_nodes, 1);
    assert!(wg_plan.active_allocations()[1].rtt_excluded);

    // One bps below threshold (2499) keeps fedora-blade eligible and absorbs overflow past g15-01.
    let nodes_below = [g15_node(1, 100), fedora_blade_node(6, 250, 2_499)];
    let layers_overflow = [
        layer(0, 600, 2_048),
        layer(1, 600, 2_048),
        layer(2, 600, 2_048),
    ];
    let hybrid = plan_halda_placement(&nodes_below, &layers_overflow, config)
        .expect("hybrid placement across g15-01 and fedora-blade");
    assert_eq!(hybrid.psi_yielded_nodes, 0);
    assert_eq!(hybrid.inter_node_hops, 1);
    assert_eq!(hybrid.active_allocations()[0].layer_count, 1);
    assert_eq!(hybrid.active_allocations()[1].layer_count, 2);
    assert!(!hybrid.active_allocations()[1].psi_yielded);

    // When fedora-blade yields above threshold and g15-01 alone cannot hold 3 GiB, fail closed.
    let nodes_high_psi = [g15_node(1, 100), fedora_blade_node(6, 250, 4_200)];
    let err = plan_halda_placement(&nodes_high_psi, &layers_overflow, config)
        .expect_err("yielding remote node must not be overcommitted");
    assert_eq!(
        err,
        HaldaPlanError::InsufficientClusterRam {
            required_bytes: 1_800 * HALDA_MIB_BYTES,
            available_bytes: 1_024 * HALDA_MIB_BYTES,
        }
    );
    assert!(!format!("{err}").is_empty());

    // If all nodes yield, return NoEligibleNodes.
    let all_yielding = [g15_node(4, 7_500), fedora_blade_node(6, 250, 2_500)];
    let none_err = plan_halda_placement(&all_yielding, &layers_fit_local, config)
        .expect_err("all nodes yielding must return NoEligibleNodes");
    assert_eq!(none_err, HaldaPlanError::NoEligibleNodes);
}

#[test]
fn halda_ram_budget_and_remote_rtt_boundary_oracle() {
    let config = HaldaPlacementConfig {
        max_stage_rtt_us: 2_000,
    };

    // Exact RAM budget fit on g15-01: 2 x 512 MiB == 1024 MiB -> 2 layers on node 1, 3rd spills to node 2.
    let nodes = [g15_node(1, 0), fedora_blade_node(2, 2_000, 0)];
    let layers = [
        layer(0, 512, 2_048),
        layer(1, 512, 2_048),
        layer(2, 512, 2_048),
    ];
    let plan = plan_halda_placement(&nodes, &layers, config)
        .expect("exact RTT == max_stage_rtt_us and exact RAM fit must succeed");
    assert_eq!(plan.rtt_excluded_nodes, 0);
    assert_eq!(
        plan.active_allocations()[0].assigned_bytes,
        1_024 * HALDA_MIB_BYTES
    );
    assert_eq!(plan.active_allocations()[0].layer_count, 2);
    assert_eq!(
        plan.active_allocations()[1].assigned_bytes,
        512 * HALDA_MIB_BYTES
    );
    assert_eq!(plan.active_allocations()[1].layer_count, 1);
    assert_eq!(plan.inter_node_hops, 1);

    // Remote node with RTT == max_stage_rtt_us + 1 (2001 us) is excluded.
    let high_rtt_nodes = [g15_node(2, 0), fedora_blade_node(6, 2_001, 0)];
    let local_layers = [layer(0, 512, 2_048)];
    let rtt_plan = plan_halda_placement(&high_rtt_nodes, &local_layers, config)
        .expect("local node still serves when remote exceeds RTT cap");
    assert_eq!(rtt_plan.rtt_excluded_nodes, 1);
    assert!(rtt_plan.active_allocations()[1].rtt_excluded);
    assert_eq!(rtt_plan.active_allocations()[1].layer_count, 0);
    assert_eq!(rtt_plan.active_allocations()[0].layer_count, 1);

    // LocalPcie node is exempt from max_stage_rtt_us even if its RTT > max_stage_rtt_us.
    let mut local_high_rtt = g15_node(2, 0);
    local_high_rtt.rtt_us = 5_000;
    let local_exempt = plan_halda_placement(&[local_high_rtt], &local_layers, config)
        .expect("LocalPcie node must not be RTT-excluded");
    assert_eq!(local_exempt.rtt_excluded_nodes, 0);
    assert_eq!(local_exempt.inter_node_hops, 0);
    assert_eq!(local_exempt.active_allocations()[0].layer_count, 1);

    // Total cluster RAM suffices (2 GiB) but a single 1500 MiB layer fits on neither 1 GiB node.
    let split_nodes = [g15_node(1, 0), fedora_blade_node(1, 200, 0)];
    let giant_layer = [layer(7, 1_500, 1_024)];
    let giant_err = plan_halda_placement(&split_nodes, &giant_layer, config)
        .expect_err("layer larger than every single node must fail");
    assert_eq!(
        giant_err,
        HaldaPlanError::LayerExceedsSingleNodeRam {
            layer_idx: 7,
            weight_bytes: 1_500 * HALDA_MIB_BYTES,
        }
    );
}

#[test]
fn halda_dp_cost_tie_break_and_validation_boundaries_oracle() {
    let config = HaldaPlacementConfig {
        max_stage_rtt_us: 2_000,
    };

    // Validation errors.
    assert_eq!(
        plan_halda_placement(&[], &[layer(0, 10, 0)], config),
        Err(HaldaPlanError::InvalidNodeCount)
    );
    let too_many_nodes: Vec<HaldaNodeSpec> = (0..=MAX_HALDA_NODES as u16)
        .map(|id| HaldaNodeSpec {
            node_id: id,
            ..g15_node(1, 0)
        })
        .collect();
    assert_eq!(
        plan_halda_placement(&too_many_nodes, &[layer(0, 10, 0)], config),
        Err(HaldaPlanError::InvalidNodeCount)
    );

    assert_eq!(
        plan_halda_placement(&[g15_node(1, 0)], &[], config),
        Err(HaldaPlanError::InvalidLayerCount)
    );
    let too_many_layers: Vec<HaldaLayerSpec> = (0..=MAX_HALDA_LAYERS as u16)
        .map(|i| layer(i, 1, 0))
        .collect();
    assert_eq!(
        plan_halda_placement(&[g15_node(1, 0)], &too_many_layers, config),
        Err(HaldaPlanError::InvalidLayerCount)
    );

    // Duplicate node_id rejected.
    assert_eq!(
        plan_halda_placement(
            &[g15_node(1, 0), g15_node(1, 0)],
            &[layer(0, 10, 0)],
            config
        ),
        Err(HaldaPlanError::DuplicateNodeId(1))
    );

    // Invalid node specs (zero bw, zero compute, psi > 10_000, yield == 0, yield > 10_000).
    let mut bad_bw = g15_node(1, 0);
    bad_bw.bandwidth_mb_per_s = 0;
    assert_eq!(
        plan_halda_placement(&[bad_bw], &[layer(0, 10, 0)], config),
        Err(HaldaPlanError::InvalidNodeSpec(1))
    );
    let mut bad_compute = g15_node(1, 0);
    bad_compute.compute_us_per_mib = 0;
    assert_eq!(
        plan_halda_placement(&[bad_compute], &[layer(0, 10, 0)], config),
        Err(HaldaPlanError::InvalidNodeSpec(1))
    );
    let mut bad_psi = g15_node(1, HALDA_PSI_BPS_SCALE + 1);
    bad_psi.node_id = 42;
    assert_eq!(
        plan_halda_placement(&[bad_psi], &[layer(0, 10, 0)], config),
        Err(HaldaPlanError::InvalidNodeSpec(42))
    );
    let mut bad_yield_zero = g15_node(1, 0);
    bad_yield_zero.psi_yield_threshold_bps = 0;
    assert_eq!(
        plan_halda_placement(&[bad_yield_zero], &[layer(0, 10, 0)], config),
        Err(HaldaPlanError::InvalidNodeSpec(1))
    );
    let mut bad_yield_hi = g15_node(1, 0);
    bad_yield_hi.psi_yield_threshold_bps = HALDA_PSI_BPS_SCALE + 1;
    assert_eq!(
        plan_halda_placement(&[bad_yield_hi], &[layer(0, 10, 0)], config),
        Err(HaldaPlanError::InvalidNodeSpec(1))
    );

    // Invalid layer weight == 0.
    assert_eq!(
        plan_halda_placement(&[g15_node(1, 0)], &[layer(3, 0, 100)], config),
        Err(HaldaPlanError::InvalidLayerSpec(3))
    );

    // Zero RAM node is ineligible -> NoEligibleNodes.
    assert_eq!(
        plan_halda_placement(&[g15_node(0, 0)], &[layer(0, 1, 0)], config),
        Err(HaldaPlanError::NoEligibleNodes)
    );

    // Arithmetic overflow on total cluster RAM or required bytes.
    let huge_a = HaldaNodeSpec {
        node_id: 10,
        ram_budget_bytes: u64::MAX,
        ..g15_node(1, 0)
    };
    let huge_b = HaldaNodeSpec {
        node_id: 11,
        ram_budget_bytes: 1,
        ..g15_node(1, 0)
    };
    assert_eq!(
        plan_halda_placement(&[huge_a, huge_b], &[layer(0, 1, 0)], config),
        Err(HaldaPlanError::ArithmeticOverflow)
    );
    let huge_layers = [
        HaldaLayerSpec {
            layer_idx: 0,
            weight_bytes: u64::MAX,
            activation_bytes: 0,
        },
        HaldaLayerSpec {
            layer_idx: 1,
            weight_bytes: 1,
            activation_bytes: 0,
        },
    ];
    assert_eq!(
        plan_halda_placement(&[huge_a], &huge_layers, config),
        Err(HaldaPlanError::ArithmeticOverflow)
    );

    // Initial placement on a remote-only cluster counts the initial dispatch hop and charges RTT + xfer.
    let remote_only = [fedora_blade_node(4, 300, 1_000)];
    let remote_layers = [layer(0, 10, 1_048_576), layer(1, 10, 1_048_576)];
    let remote_plan = plan_halda_placement(&remote_only, &remote_layers, config)
        .expect("remote-only cluster should succeed");
    assert_eq!(remote_plan.inter_node_hops, 1);
    // Compute per 10 MiB = 900 us; PSI penalty at 1000 bps = 90 us -> 990 us per layer.
    // Hop 0: rtt 300 us + ceil(1_048_576 * 1_000_000 / (290 * 1_048_576)) = 300 + 3449 = 3749 us.
    // Total = 990 + 3749 + 990 = 5729 us.
    assert_eq!(remote_plan.total_cost_us, 5_729);
    assert_eq!(remote_plan.active_allocations()[0].estimated_cost_us, 5_729);

    // Deterministic tie-breaking by lower node_id when costs are identical,
    // and strictly lower cost beats lower node_id when costs differ.
    let tie_hi = HaldaNodeSpec {
        node_id: 20,
        ..g15_node(2, 0)
    };
    let tie_lo = HaldaNodeSpec {
        node_id: 5,
        ..g15_node(2, 0)
    };
    let tie_plan = plan_halda_placement(&[tie_hi, tie_lo], &[layer(0, 16, 0)], config)
        .expect("equal-cost nodes break ties deterministically by node_id");
    assert_eq!(tie_plan.active_allocations()[0].layer_count, 0);
    assert_eq!(tie_plan.active_allocations()[1].layer_count, 1);
    for trailing in &tie_plan.allocations[tie_plan.node_count..] {
        assert_eq!(trailing.node_id, 0);
        assert_eq!(trailing.layer_count, 0);
        assert!(!trailing.psi_yielded);
        assert!(!trailing.rtt_excluded);
    }

    let fast_hi_id = HaldaNodeSpec {
        node_id: 20,
        compute_us_per_mib: 10,
        ..g15_node(2, 0)
    };
    let slow_lo_id = HaldaNodeSpec {
        node_id: 5,
        compute_us_per_mib: 80,
        ..g15_node(2, 0)
    };
    let cost_beats_id = plan_halda_placement(&[fast_hi_id, slow_lo_id], &[layer(0, 16, 0)], config)
        .expect("strictly cheaper node must beat lower node_id");
    assert_eq!(cost_beats_id.active_allocations()[0].layer_count, 1);
    assert_eq!(cost_beats_id.active_allocations()[1].layer_count, 0);

    // Exact MAX_HALDA_NODES and MAX_HALDA_LAYERS boundary succeeds.
    let max_nodes: Vec<HaldaNodeSpec> = (0..MAX_HALDA_NODES as u16)
        .map(|id| HaldaNodeSpec {
            node_id: id,
            ..g15_node(1, 0)
        })
        .collect();
    let max_layers: Vec<HaldaLayerSpec> = (0..MAX_HALDA_LAYERS as u16)
        .map(|idx| layer(idx, 1, 0))
        .collect();
    let max_plan = plan_halda_placement(&max_nodes, &max_layers, config)
        .expect("exact max nodes and layers bounds must succeed");
    assert_eq!(max_plan.node_count, MAX_HALDA_NODES);
    assert_eq!(max_plan.total_layers_placed, MAX_HALDA_LAYERS);

    // Display coverage for every HaldaPlanError variant.
    for err in [
        HaldaPlanError::InvalidNodeCount,
        HaldaPlanError::InvalidLayerCount,
        HaldaPlanError::DuplicateNodeId(1),
        HaldaPlanError::InvalidNodeSpec(2),
        HaldaPlanError::InvalidLayerSpec(3),
        HaldaPlanError::NoEligibleNodes,
        HaldaPlanError::InsufficientClusterRam {
            required_bytes: 2,
            available_bytes: 1,
        },
        HaldaPlanError::LayerExceedsSingleNodeRam {
            layer_idx: 4,
            weight_bytes: 9,
        },
        HaldaPlanError::ArithmeticOverflow,
    ] {
        assert!(!format!("{err}").is_empty());
    }
}

#[test]
fn silicon_governor_smu_indeterminate_n13_oracle() {
    let mut gov = SiliconGovernor::new(SiliconGovernorConfig::default());

    // Missing SMU clock frame -> Indeterminate(CollectionFailed(Unavailable)), never Variance.
    let missing_smu = SiliconSample {
        requested_phase: SiliconPhase::DecodeKnee,
        smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
        smu_clocks: None,
        observed_sm_clock_mhz: Some(1050),
        health_signal: SiliconHealthSignal::Healthy,
    };
    let d1 = step_silicon_governor(&mut gov, &missing_smu);
    assert_eq!(
        d1.assessment,
        Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
    );
    assert_eq!(d1.health_status, SiliconHealthStatus::Healthy);
    assert_eq!(d1.ratchet_steps, 0);

    // Missing GPU SM clock reading -> Indeterminate(CollectionFailed(Unavailable)).
    let missing_gpu = SiliconSample {
        requested_phase: SiliconPhase::Prefill,
        smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
        smu_clocks: Some(valid_smu(1200)),
        observed_sm_clock_mhz: None,
        health_signal: SiliconHealthSignal::Healthy,
    };
    let d2 = step_silicon_governor(&mut gov, &missing_gpu);
    assert_eq!(
        d2.assessment,
        Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
    );

    // Unrecognized ryzen_smu_drv pm_table version (!= 0x00400005) -> Indeterminate(Unsupported).
    let bad_abi = SiliconSample {
        requested_phase: SiliconPhase::HybridMoE,
        smu_pm_table_version: 0x0040_0004,
        smu_clocks: Some(valid_smu(1600)),
        observed_sm_clock_mhz: Some(1140),
        health_signal: SiliconHealthSignal::Healthy,
    };
    let d3 = step_silicon_governor(&mut gov, &bad_abi);
    assert_eq!(
        d3.assessment,
        Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unsupported))
    );
    assert_eq!(gov.fault_count(), 0);
    assert_eq!(gov.ratchet_steps(), 0);
}

#[test]
fn silicon_governor_ratchet_and_variance_escalation_oracle() {
    assert_eq!(CLOCK_FLOOR_RATCHET_STEP_MHZ, 45);
    assert_eq!(RYZEN_SMU_PM_TABLE_VERSION_CEZANNE, 0x0040_0005);

    let cfg = SiliconGovernorConfig {
        min_sm_clock_mhz: 1050,
        max_sm_clock_mhz: 1150,
        decode_knee_sm_clock_mhz: 1050,
        quarantine_fault_threshold: 3,
        ..SiliconGovernorConfig::default()
    };
    let mut gov = SiliconGovernor::new(cfg);
    assert_eq!(gov.sm_clock_floor_mhz(), 1050);
    assert_eq!(gov.health_status(), SiliconHealthStatus::Healthy);

    // 1st undervolt fault (AbftBitFlip): +45 MHz floor ratchet (1050 -> 1095), Ratcheted, Variance::Broken.
    let fault1 = SiliconSample {
        requested_phase: SiliconPhase::DecodeKnee,
        smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
        smu_clocks: Some(valid_smu(1200)),
        observed_sm_clock_mhz: Some(1050),
        health_signal: SiliconHealthSignal::AbftBitFlip,
    };
    let d1 = step_silicon_governor(&mut gov, &fault1);
    assert_eq!(d1.assessment, Assessment::Variance(Variance::Broken));
    assert_eq!(d1.health_status, SiliconHealthStatus::Ratcheted);
    assert_eq!(d1.directive.sm_clock_floor_mhz, 1095);
    assert_eq!(d1.directive.target_sm_clock_mhz, 1095);
    assert_eq!(d1.fault_count, 1);
    assert_eq!(d1.ratchet_steps, 1);

    // Subsequent Healthy sample at 1095 MHz holds ratcheted floor monotonically (never drops back to 1050).
    let healthy_at_floor = SiliconSample {
        requested_phase: SiliconPhase::DecodeKnee,
        smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
        smu_clocks: Some(valid_smu(1200)),
        observed_sm_clock_mhz: Some(1095),
        health_signal: SiliconHealthSignal::Healthy,
    };
    let d2 = step_silicon_governor(&mut gov, &healthy_at_floor);
    assert_eq!(d2.assessment, Assessment::Satisfied);
    assert_eq!(d2.directive.sm_clock_floor_mhz, 1095);
    assert_eq!(d2.directive.target_sm_clock_mhz, 1095);

    // Healthy sample observed below ratcheted floor (1094 < 1095) -> Variance::ValueDiffers.
    let under_floor = SiliconSample {
        observed_sm_clock_mhz: Some(1094),
        ..healthy_at_floor
    };
    let d3 = step_silicon_governor(&mut gov, &under_floor);
    assert_eq!(d3.assessment, Assessment::Variance(Variance::ValueDiffers));

    // 2nd fault (SmidCanaryFault): +45 MHz -> 1140 MHz.
    let fault2 = SiliconSample {
        health_signal: SiliconHealthSignal::SmidCanaryFault,
        ..fault1
    };
    let d4 = step_silicon_governor(&mut gov, &fault2);
    assert_eq!(d4.directive.sm_clock_floor_mhz, 1140);
    assert_eq!(d4.health_status, SiliconHealthStatus::Ratcheted);
    assert_eq!(d4.fault_count, 2);
    assert_eq!(d4.ratchet_steps, 2);

    // 3rd fault hits quarantine_fault_threshold == 3 and clamps floor at max_sm_clock_mhz (1150).
    let d5 = step_silicon_governor(&mut gov, &fault2);
    assert_eq!(d5.directive.sm_clock_floor_mhz, 1150);
    assert_eq!(d5.directive.target_sm_clock_mhz, 1150);
    assert_eq!(d5.health_status, SiliconHealthStatus::Quarantined);
    assert_eq!(d5.assessment, Assessment::Variance(Variance::Broken));
    assert_eq!(d5.fault_count, 3);
    assert_eq!(d5.ratchet_steps, 3);

    // 4th fault at ceiling does not increment ratchet_steps past ceiling.
    let d6 = step_silicon_governor(&mut gov, &fault2);
    assert_eq!(d6.directive.sm_clock_floor_mhz, 1150);
    assert_eq!(d6.ratchet_steps, 3);
    assert_eq!(d6.fault_count, 4);

    // Once Quarantined, even a Healthy sample continues surfacing Variance::Broken.
    let healthy_post_q = SiliconSample {
        observed_sm_clock_mhz: Some(1150),
        ..healthy_at_floor
    };
    let d7 = step_silicon_governor(&mut gov, &healthy_post_q);
    assert_eq!(d7.assessment, Assessment::Variance(Variance::Broken));
    assert_eq!(d7.health_status, SiliconHealthStatus::Quarantined);

    // Severe faults (NonEccPageBitRot, MercurialCoreStall) quarantine immediately on 1st strike.
    for severe in [
        SiliconHealthSignal::NonEccPageBitRot,
        SiliconHealthSignal::MercurialCoreStall,
    ] {
        let mut fresh = SiliconGovernor::new(SiliconGovernorConfig::default());
        let dec = step_silicon_governor(
            &mut fresh,
            &SiliconSample {
                requested_phase: SiliconPhase::Prefill,
                smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
                smu_clocks: None,
                observed_sm_clock_mhz: None,
                health_signal: severe,
            },
        );
        assert_eq!(dec.health_status, SiliconHealthStatus::Quarantined);
        assert_eq!(dec.assessment, Assessment::Variance(Variance::Broken));
        assert_eq!(dec.directive.sm_clock_floor_mhz, 945);
    }
}

#[test]
fn silicon_governor_phase_profiles_and_fclk_oracle() {
    let cfg = SiliconGovernorConfig::default();
    let mut gov = SiliconGovernor::new(cfg);

    // Prefill boosts SM to 1500 MHz, peak MCLK 6000 MHz, STAPM 35 W.
    let prefill = step_silicon_governor(
        &mut gov,
        &SiliconSample {
            requested_phase: SiliconPhase::Prefill,
            smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
            smu_clocks: Some(valid_smu(1200)),
            observed_sm_clock_mhz: Some(1500),
            health_signal: SiliconHealthSignal::Healthy,
        },
    );
    assert_eq!(prefill.assessment, Assessment::Satisfied);
    assert_eq!(prefill.directive.phase, SiliconPhase::Prefill);
    assert_eq!(prefill.directive.target_sm_clock_mhz, 1500);
    assert_eq!(prefill.directive.target_mclk_mhz, 6000);
    assert_eq!(prefill.directive.target_fclk_mhz, 1200);
    assert_eq!(prefill.directive.target_stapm_mw, 35_000);

    // DecodeKnee drops SM to 1050 MHz while keeping peak MCLK 6000 MHz and lower STAPM 25 W.
    let decode = step_silicon_governor(
        &mut gov,
        &SiliconSample {
            requested_phase: SiliconPhase::DecodeKnee,
            smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
            smu_clocks: Some(valid_smu(1200)),
            observed_sm_clock_mhz: Some(1050),
            health_signal: SiliconHealthSignal::Healthy,
        },
    );
    assert_eq!(decode.assessment, Assessment::Satisfied);
    assert_eq!(decode.directive.phase, SiliconPhase::DecodeKnee);
    assert_eq!(decode.directive.target_sm_clock_mhz, 1050);
    assert_eq!(decode.directive.target_mclk_mhz, 6000);
    assert_eq!(decode.directive.target_stapm_mw, 25_000);

    // HybridMoE raises Ryzen STAPM to 45 W and requires 1600 MHz 1:1:1 FCLK.
    let hybrid_ok = step_silicon_governor(
        &mut gov,
        &SiliconSample {
            requested_phase: SiliconPhase::HybridMoE,
            smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
            smu_clocks: Some(valid_smu(1600)),
            observed_sm_clock_mhz: Some(1140),
            health_signal: SiliconHealthSignal::Healthy,
        },
    );
    assert_eq!(hybrid_ok.assessment, Assessment::Satisfied);
    assert_eq!(hybrid_ok.directive.target_fclk_mhz, 1600);
    assert_eq!(hybrid_ok.directive.target_stapm_mw, 45_000);
    assert_eq!(hybrid_ok.directive.target_sm_clock_mhz, 1140);

    // HybridMoE with FCLK sagging to 1209 MHz (< 1600 MHz) surfaces Variance::ValueDiffers.
    let hybrid_sag = step_silicon_governor(
        &mut gov,
        &SiliconSample {
            requested_phase: SiliconPhase::HybridMoE,
            smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
            smu_clocks: Some(valid_smu(1209)),
            observed_sm_clock_mhz: Some(1140),
            health_signal: SiliconHealthSignal::Healthy,
        },
    );
    assert_eq!(
        hybrid_sag.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
}

fn g15_three_tier_budget() -> HaldaThreeTierBudget {
    HaldaThreeTierBudget {
        t0_vram_budget_bytes: G15_VRAM_BUDGET_BYTES,
        t1_ram_budget_bytes: G15_USABLE_RAM_BYTES,
        t1_os_headroom_bytes: 1_024 * HALDA_MIB_BYTES,
        t2_nvme_budget_bytes: 64 * 1_024 * HALDA_MIB_BYTES,
        nvme_odirect_mib_per_s: G15_NVME_ODIRECT_MIB_PER_S,
        nvme_base_latency_us: 80,
        layer0_1_gpu_compute_us: 800,
    }
}

fn qwen4_35b_edge_workload() -> HaldaThreeTierWorkload {
    HaldaThreeTierWorkload {
        t0_trunk_and_attention_bytes: 3_100 * HALDA_MIB_BYTES,
        t0_mtp_head_bytes: 420 * HALDA_MIB_BYTES,
        t0_hot_experts_bytes: 256 * HALDA_MIB_BYTES,
        t1_expert_pool_bytes: 5_600 * HALDA_MIB_BYTES,
        t1_expert_count: 256,
        t2_engram_slab_bytes: 20_992 * HALDA_MIB_BYTES,
        t2_cold_experts_bytes: 0,
        engram_vram_bytes: 0,
        engram_ram_bytes: 0,
        engram_step0_read_bytes: 16 * HALDA_ENGRAM_PAGE_BYTES,
    }
}

#[test]
fn halda_three_tier_qwen4_engram_placement_and_prefetch_oracle() {
    assert_eq!(HALDA_ENGRAM_PAGE_BYTES, 4_096);
    assert_eq!(G15_VRAM_BUDGET_BYTES, 4_096 * HALDA_MIB_BYTES);
    assert_eq!(G15_USABLE_RAM_BYTES, 7_270 * HALDA_MIB_BYTES);
    assert_eq!(G15_NVME_ODIRECT_MIB_PER_S, 3_359);

    let budget = g15_three_tier_budget();
    let workload = qwen4_35b_edge_workload();

    // Canonical Qwen4-35B-A3B-Edge placement on g15-01:
    // Tier 0 <= 4096 MiB (3776 MiB used), Tier 1 <= 7.10 GiB with 1 GiB OS headroom (5600 MiB used),
    // Tier 2 NVMe 20.5 GiB Engram slab at 0 B VRAM / 0 B RAM, Step-0 prefetch 99 us < 800 us.
    let plan = plan_halda_three_tier(budget, workload)
        .expect("Qwen4-35B-A3B-Edge must fit g15-01 3-tier envelope");
    assert_eq!(plan.t0_vram_used_bytes, 3_776 * HALDA_MIB_BYTES);
    assert_eq!(plan.t0_vram_free_bytes, 320 * HALDA_MIB_BYTES);
    assert_eq!(plan.t1_ram_used_bytes, 5_600 * HALDA_MIB_BYTES);
    assert_eq!(plan.t1_ram_headroom_bytes, 1_670 * HALDA_MIB_BYTES);
    assert_eq!(plan.t1_expert_count, 256);
    assert_eq!(plan.t2_nvme_used_bytes, 20_992 * HALDA_MIB_BYTES);
    assert_eq!(plan.t2_nvme_free_bytes, 44_544 * HALDA_MIB_BYTES);
    assert_eq!(plan.engram_vram_bytes, 0);
    assert_eq!(plan.engram_ram_bytes, 0);
    // xfer = ceil(65536 * 1_000_000 / (3359 * 1_048_576)) = 19 us; total = 80 + 19 = 99 us.
    assert_eq!(plan.step0_engram_prefetch_us, 99);
    assert_eq!(plan.prefetch_slack_us, 701);

    // Exact Tier 0 VRAM fit succeeds; +1 byte rejects with Tier0VramExceeded.
    let mut exact_t0 = workload;
    exact_t0.t0_hot_experts_bytes = 576 * HALDA_MIB_BYTES;
    let exact_t0_plan =
        plan_halda_three_tier(budget, exact_t0).expect("exact 4096 MiB Tier 0 fit must succeed");
    assert_eq!(exact_t0_plan.t0_vram_used_bytes, G15_VRAM_BUDGET_BYTES);
    assert_eq!(exact_t0_plan.t0_vram_free_bytes, 0);

    let mut over_t0 = exact_t0;
    over_t0.t0_hot_experts_bytes += 1;
    assert_eq!(
        plan_halda_three_tier(budget, over_t0),
        Err(HaldaThreeTierError::Tier0VramExceeded {
            required_bytes: G15_VRAM_BUDGET_BYTES + 1,
            budget_bytes: G15_VRAM_BUDGET_BYTES,
        })
    );

    // Exact Tier 1 usable RAM fit (7270 - 1024 = 6246 MiB) succeeds; +1 byte rejects.
    let t1_usable = budget.t1_ram_budget_bytes - budget.t1_os_headroom_bytes;
    let mut exact_t1 = workload;
    exact_t1.t1_expert_pool_bytes = t1_usable;
    let exact_t1_plan =
        plan_halda_three_tier(budget, exact_t1).expect("exact Tier 1 usable RAM fit must succeed");
    assert_eq!(exact_t1_plan.t1_ram_used_bytes, t1_usable);
    assert_eq!(
        exact_t1_plan.t1_ram_headroom_bytes,
        budget.t1_os_headroom_bytes
    );

    let mut over_t1 = exact_t1;
    over_t1.t1_expert_pool_bytes += 1;
    assert_eq!(
        plan_halda_three_tier(budget, over_t1),
        Err(HaldaThreeTierError::Tier1RamExceeded {
            required_bytes: t1_usable + 1,
            usable_budget_bytes: t1_usable,
        })
    );

    // Exact Tier 2 NVMe fit succeeds; +4096 bytes rejects with Tier2NvmeExceeded.
    let mut exact_t2 = workload;
    exact_t2.t2_cold_experts_bytes = budget.t2_nvme_budget_bytes - workload.t2_engram_slab_bytes;
    let exact_t2_plan =
        plan_halda_three_tier(budget, exact_t2).expect("exact Tier 2 NVMe fit must succeed");
    assert_eq!(
        exact_t2_plan.t2_nvme_used_bytes,
        budget.t2_nvme_budget_bytes
    );
    assert_eq!(exact_t2_plan.t2_nvme_free_bytes, 0);

    let mut over_t2 = exact_t2;
    over_t2.t2_cold_experts_bytes += HALDA_ENGRAM_PAGE_BYTES;
    assert_eq!(
        plan_halda_three_tier(budget, over_t2),
        Err(HaldaThreeTierError::Tier2NvmeExceeded {
            required_bytes: budget.t2_nvme_budget_bytes + HALDA_ENGRAM_PAGE_BYTES,
            budget_bytes: budget.t2_nvme_budget_bytes,
        })
    );

    // Step-0 prefetch latency must be strictly less than Layer 0-1 GPU compute window.
    let mut tight_window = budget;
    tight_window.layer0_1_gpu_compute_us = 100;
    let tight_plan = plan_halda_three_tier(tight_window, workload)
        .expect("99 us prefetch inside 100 us window must succeed");
    assert_eq!(tight_plan.step0_engram_prefetch_us, 99);
    assert_eq!(tight_plan.prefetch_slack_us, 1);

    let mut equal_window = budget;
    equal_window.layer0_1_gpu_compute_us = 99;
    assert_eq!(
        plan_halda_three_tier(equal_window, workload),
        Err(HaldaThreeTierError::EngramPrefetchExceedsComputeWindow {
            prefetch_us: 99,
            layer0_1_compute_us: 99,
        })
    );

    let mut slow_nvme = budget;
    slow_nvme.nvme_odirect_mib_per_s = 64;
    // xfer = ceil(65536 * 1_000_000 / (64 * 1_048_576)) = 977 us; total = 80 + 977 = 1057 us.
    assert_eq!(
        plan_halda_three_tier(slow_nvme, workload),
        Err(HaldaThreeTierError::EngramPrefetchExceedsComputeWindow {
            prefetch_us: 1_057,
            layer0_1_compute_us: 800,
        })
    );

    // Engram slab must consume 0 B VRAM and 0 B RAM.
    let mut leak_vram = workload;
    leak_vram.engram_vram_bytes = HALDA_ENGRAM_PAGE_BYTES;
    assert_eq!(
        plan_halda_three_tier(budget, leak_vram),
        Err(HaldaThreeTierError::EngramNotTier2Only {
            vram_bytes: HALDA_ENGRAM_PAGE_BYTES,
            ram_bytes: 0,
        })
    );

    let mut leak_ram = workload;
    leak_ram.engram_ram_bytes = HALDA_ENGRAM_PAGE_BYTES;
    assert_eq!(
        plan_halda_three_tier(budget, leak_ram),
        Err(HaldaThreeTierError::EngramNotTier2Only {
            vram_bytes: 0,
            ram_bytes: HALDA_ENGRAM_PAGE_BYTES,
        })
    );

    // 4096-byte O_DIRECT alignment enforcement on Engram slab, cold experts, and Step-0 read.
    let mut bad_slab_align = workload;
    bad_slab_align.t2_engram_slab_bytes += 512;
    assert_eq!(
        plan_halda_three_tier(budget, bad_slab_align),
        Err(HaldaThreeTierError::UnalignedNvmeSlab)
    );
    let mut bad_cold_align = workload;
    bad_cold_align.t2_cold_experts_bytes = 512;
    assert_eq!(
        plan_halda_three_tier(budget, bad_cold_align),
        Err(HaldaThreeTierError::UnalignedNvmeSlab)
    );
    let mut bad_read_align = workload;
    bad_read_align.engram_step0_read_bytes = 2_048;
    assert_eq!(
        plan_halda_three_tier(budget, bad_read_align),
        Err(HaldaThreeTierError::UnalignedNvmeSlab)
    );

    // Budget validation boundaries.
    for bad_budget in [
        HaldaThreeTierBudget {
            t0_vram_budget_bytes: 0,
            ..budget
        },
        HaldaThreeTierBudget {
            t1_ram_budget_bytes: 0,
            ..budget
        },
        HaldaThreeTierBudget {
            t1_os_headroom_bytes: budget.t1_ram_budget_bytes,
            ..budget
        },
        HaldaThreeTierBudget {
            t2_nvme_budget_bytes: 0,
            ..budget
        },
        HaldaThreeTierBudget {
            nvme_odirect_mib_per_s: 0,
            ..budget
        },
        HaldaThreeTierBudget {
            layer0_1_gpu_compute_us: 0,
            ..budget
        },
    ] {
        assert_eq!(
            plan_halda_three_tier(bad_budget, workload),
            Err(HaldaThreeTierError::InvalidBudget)
        );
    }

    // Workload validation boundaries (including zero-expert consistency).
    for bad_workload in [
        HaldaThreeTierWorkload {
            t0_trunk_and_attention_bytes: 0,
            ..workload
        },
        HaldaThreeTierWorkload {
            t2_engram_slab_bytes: 0,
            ..workload
        },
        HaldaThreeTierWorkload {
            engram_step0_read_bytes: 0,
            ..workload
        },
        HaldaThreeTierWorkload {
            t1_expert_count: 0,
            ..workload
        },
        HaldaThreeTierWorkload {
            t1_expert_pool_bytes: 0,
            t1_expert_count: 1,
            ..workload
        },
    ] {
        assert_eq!(
            plan_halda_three_tier(budget, bad_workload),
            Err(HaldaThreeTierError::InvalidWorkload)
        );
    }

    // Zero Tier 1 experts + zero Tier 1 bytes is valid (all experts in T0/T2).
    let no_t1 = HaldaThreeTierWorkload {
        t1_expert_pool_bytes: 0,
        t1_expert_count: 0,
        ..workload
    };
    let no_t1_plan =
        plan_halda_three_tier(budget, no_t1).expect("zero Tier 1 expert pool must succeed");
    assert_eq!(no_t1_plan.t1_ram_used_bytes, 0);
    assert_eq!(no_t1_plan.t1_expert_count, 0);

    // Arithmetic overflow checks on Tier 0 and Tier 2 sums.
    let overflow_t0 = HaldaThreeTierWorkload {
        t0_trunk_and_attention_bytes: u64::MAX,
        t0_mtp_head_bytes: 1,
        ..workload
    };
    assert_eq!(
        plan_halda_three_tier(budget, overflow_t0),
        Err(HaldaThreeTierError::ArithmeticOverflow)
    );
    let overflow_t2 = HaldaThreeTierWorkload {
        t2_engram_slab_bytes: u64::MAX - (u64::MAX % HALDA_ENGRAM_PAGE_BYTES),
        t2_cold_experts_bytes: HALDA_ENGRAM_PAGE_BYTES,
        ..workload
    };
    assert_eq!(
        plan_halda_three_tier(budget, overflow_t2),
        Err(HaldaThreeTierError::ArithmeticOverflow)
    );

    // Display coverage for every HaldaThreeTierError variant.
    for err in [
        HaldaThreeTierError::InvalidBudget,
        HaldaThreeTierError::InvalidWorkload,
        HaldaThreeTierError::UnalignedNvmeSlab,
        HaldaThreeTierError::EngramNotTier2Only {
            vram_bytes: 4096,
            ram_bytes: 0,
        },
        HaldaThreeTierError::Tier0VramExceeded {
            required_bytes: 2,
            budget_bytes: 1,
        },
        HaldaThreeTierError::Tier1RamExceeded {
            required_bytes: 2,
            usable_budget_bytes: 1,
        },
        HaldaThreeTierError::Tier2NvmeExceeded {
            required_bytes: 2,
            budget_bytes: 1,
        },
        HaldaThreeTierError::EngramPrefetchExceedsComputeWindow {
            prefetch_us: 900,
            layer0_1_compute_us: 800,
        },
        HaldaThreeTierError::ArithmeticOverflow,
    ] {
        assert!(!format!("{err}").is_empty());
    }
}

fn g15_preflight_observation<'a>() -> HardwareLockoutObservation<'a> {
    HardwareLockoutObservation {
        gpu_class: GpuComputeClass::GeForceAmpereSm86,
        requested_precision: TensorPrecisionMode::Int8AccumInt32,
        bar1_aperture_bytes: Some(G15_VRAM_BUDGET_BYTES),
        total_vram_bytes: Some(G15_VRAM_BUDGET_BYTES),
        installed_physical_ram_bytes: EXPECTED_PHYSICAL_RAM_8GIB_BYTES,
        usable_os_ram_bytes: Some(G15_USABLE_RAM_BYTES),
        max_tolerated_bios_reserved_bytes: 256 * HALDA_MIB_BYTES,
        amd_pstate_epp: Some("performance\n"),
    }
}

#[test]
fn hardware_lockout_preflight_sm86_bar1_uma_epp_oracle() {
    assert_eq!(AMD_PSTATE_EPP_PERFORMANCE, "performance");
    assert_eq!(
        EXPECTED_PHYSICAL_RAM_8GIB_BYTES,
        8 * 1_024 * HALDA_MIB_BYTES
    );

    // Canonical g15-01 profile: INT8->INT32 unthrottled, BAR1 == 4096 MiB VRAM,
    // amd-pstate-epp == "performance", stolen BIOS UMA RAM flagged (922 MiB > 256 MiB).
    let base = g15_preflight_observation();
    let ok = HardwareLockoutPreflight::evaluate(&base);
    assert!(ok.admitted_for_inference);
    assert_eq!(ok.assessment, Assessment::Satisfied);
    assert!(!ok.sm86_fp16_fp32_throttled);
    assert_eq!(
        ok.recommended_precision,
        RecommendedTensorMode::KeepRequested
    );
    assert!(ok.bar1_matches_vram);
    assert!(ok.bios_uma_ram_stolen);
    assert_eq!(
        ok.stolen_bios_ram_bytes,
        EXPECTED_PHYSICAL_RAM_8GIB_BYTES - G15_USABLE_RAM_BYTES
    );
    assert!(ok.amd_pstate_epp_performance);

    // FP16->FP16 (2x unthrottled) is also admitted on GeForce sm_86.
    let fp16_ok = HardwareLockoutPreflight::evaluate(&HardwareLockoutObservation {
        requested_precision: TensorPrecisionMode::Fp16AccumFp16,
        ..base
    });
    assert!(fp16_ok.admitted_for_inference);
    assert_eq!(fp16_ok.assessment, Assessment::Satisfied);
    assert!(!fp16_ok.sm86_fp16_fp32_throttled);
    assert_eq!(
        fp16_ok.recommended_precision,
        RecommendedTensorMode::KeepRequested
    );

    // GeForce Ampere sm_86 FP16->FP32 triggers 50% throttle lockout and recommends INT8->INT32 / FP16->FP16.
    let throttled = HardwareLockoutPreflight::evaluate(&HardwareLockoutObservation {
        requested_precision: TensorPrecisionMode::Fp16AccumFp32,
        ..base
    });
    assert!(!throttled.admitted_for_inference);
    assert_eq!(
        throttled.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
    assert!(throttled.sm86_fp16_fp32_throttled);
    assert_eq!(
        throttled.recommended_precision,
        RecommendedTensorMode::Int8AccumInt32OrFp16AccumFp16
    );
    assert!(throttled.bar1_matches_vram);
    assert!(throttled.amd_pstate_epp_performance);

    // Non-consumer/unthrottled GPU using FP16->FP32 is NOT flagged as sm_86 throttled.
    let workstation = HardwareLockoutPreflight::evaluate(&HardwareLockoutObservation {
        gpu_class: GpuComputeClass::UnthrottledOther,
        requested_precision: TensorPrecisionMode::Fp16AccumFp32,
        ..base
    });
    assert!(workstation.admitted_for_inference);
    assert!(!workstation.sm86_fp16_fp32_throttled);
    assert_eq!(
        workstation.recommended_precision,
        RecommendedTensorMode::KeepRequested
    );

    // BAR1 != total_vram denies admission (both smaller 256 MiB BAR1 and larger mismatch).
    for bad_bar1 in [256 * HALDA_MIB_BYTES, G15_VRAM_BUDGET_BYTES + 1] {
        let rep = HardwareLockoutPreflight::evaluate(&HardwareLockoutObservation {
            bar1_aperture_bytes: Some(bad_bar1),
            ..base
        });
        assert!(!rep.admitted_for_inference);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::ValueDiffers));
        assert!(!rep.bar1_matches_vram);
    }

    // Stolen BIOS UMA RAM exact boundary: stolen == max_tolerated -> false; +1 -> true.
    let at_tolerance = HardwareLockoutPreflight::evaluate(&HardwareLockoutObservation {
        usable_os_ram_bytes: Some(EXPECTED_PHYSICAL_RAM_8GIB_BYTES - 256 * HALDA_MIB_BYTES),
        ..base
    });
    assert!(at_tolerance.admitted_for_inference);
    assert!(!at_tolerance.bios_uma_ram_stolen);
    assert_eq!(at_tolerance.stolen_bios_ram_bytes, 256 * HALDA_MIB_BYTES);

    let above_tolerance = HardwareLockoutPreflight::evaluate(&HardwareLockoutObservation {
        usable_os_ram_bytes: Some(EXPECTED_PHYSICAL_RAM_8GIB_BYTES - 256 * HALDA_MIB_BYTES - 1),
        ..base
    });
    assert!(above_tolerance.admitted_for_inference);
    assert!(above_tolerance.bios_uma_ram_stolen);
    assert_eq!(
        above_tolerance.stolen_bios_ram_bytes,
        256 * HALDA_MIB_BYTES + 1
    );

    // amd-pstate-epp != "performance" (e.g. default "balance_performance") denies admission.
    for bad_epp in ["balance_performance", "power", "default"] {
        let rep = HardwareLockoutPreflight::evaluate(&HardwareLockoutObservation {
            amd_pstate_epp: Some(bad_epp),
            ..base
        });
        assert!(!rep.admitted_for_inference);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::ValueDiffers));
        assert!(!rep.amd_pstate_epp_performance);
    }

    // Missing or zero required observations -> Indeterminate(Unavailable) under N13, never Variance.
    for missing in [
        HardwareLockoutObservation {
            bar1_aperture_bytes: None,
            ..base
        },
        HardwareLockoutObservation {
            bar1_aperture_bytes: Some(0),
            ..base
        },
        HardwareLockoutObservation {
            total_vram_bytes: None,
            ..base
        },
        HardwareLockoutObservation {
            total_vram_bytes: Some(0),
            ..base
        },
        HardwareLockoutObservation {
            usable_os_ram_bytes: None,
            ..base
        },
        HardwareLockoutObservation {
            usable_os_ram_bytes: Some(0),
            ..base
        },
        HardwareLockoutObservation {
            amd_pstate_epp: None,
            ..base
        },
        HardwareLockoutObservation {
            amd_pstate_epp: Some("  \n"),
            ..base
        },
    ] {
        let rep = HardwareLockoutPreflight::evaluate(&missing);
        assert!(!rep.admitted_for_inference);
        assert_eq!(
            rep.assessment,
            Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
        );
        assert!(!rep.bar1_matches_vram);
        assert!(!rep.bios_uma_ram_stolen);
        assert_eq!(rep.stolen_bios_ram_bytes, 0);
        assert!(!rep.amd_pstate_epp_performance);
    }

    // Impossible RAM observations (installed == 0 or usable > installed) -> Indeterminate(Unsupported).
    for unsupported in [
        HardwareLockoutObservation {
            installed_physical_ram_bytes: 0,
            ..base
        },
        HardwareLockoutObservation {
            usable_os_ram_bytes: Some(EXPECTED_PHYSICAL_RAM_8GIB_BYTES + 1),
            ..base
        },
    ] {
        let rep = HardwareLockoutPreflight::evaluate(&unsupported);
        assert!(!rep.admitted_for_inference);
        assert_eq!(
            rep.assessment,
            Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unsupported))
        );
        assert!(rep.bar1_matches_vram);
        assert!(!rep.bios_uma_ram_stolen);
        assert_eq!(rep.stolen_bios_ram_bytes, 0);
        assert!(rep.amd_pstate_epp_performance);
    }
}

fn g15_cold_slab_budget() -> ColdSlabBudget {
    ColdSlabBudget {
        three_tier: g15_three_tier_budget(),
        t1_max_hot_experts: HALDA_MAX_T1_HOT_EXPERTS,
        t1_zram_isolated: true,
        les_mtp_overlap_window_us: 1_200,
    }
}

fn g15_cold_slab_workload() -> ColdSlabWorkload {
    ColdSlabWorkload {
        t0_trunk_and_attention_bytes: 2_800 * HALDA_MIB_BYTES,
        t0_mtp_head_bytes: 384 * HALDA_MIB_BYTES,
        t0_hot_experts_bytes: 512 * HALDA_MIB_BYTES,
        t1_hot_expert_pool_bytes: 5_120 * HALDA_MIB_BYTES,
        t1_hot_expert_count: HALDA_MAX_T1_HOT_EXPERTS,
        zram_weight_spill_bytes: 0,
        t2_sgntegrm_bytes: 16_384 * HALDA_MIB_BYTES,
        t2_skill_engram_bytes: 2_048 * HALDA_MIB_BYTES,
        t2_sgntmoe_cold_bytes: 12_288 * HALDA_MIB_BYTES,
        engram_vram_bytes: 0,
        engram_ram_bytes: 0,
        engram_step0_read_bytes: 65_536,
        cold_expert_prefetch_bytes: 2 * HALDA_MIB_BYTES,
    }
}

#[test]
fn cold_slab_sgntmoe_skill_engram_admission_oracle() {
    assert_eq!(HALDA_MAX_T1_HOT_EXPERTS, 128);

    let budget = g15_cold_slab_budget();
    let workload = g15_cold_slab_workload();

    // Canonical g15-01 post-Von-Neumann cold-slab admission:
    // Tier 0 <= 4096 MiB (3696 MiB used), Tier 1 Top-128 hot experts <= 6246 MiB usable RAM with zram isolation,
    // Tier 2 NVMe SGNTEGRM (16 GiB) + SkillEngram (2 GiB) + SGNTMOE (12 GiB) at 0 B VRAM / 0 B RAM.
    // Cold prefetch: ceil(2 MiB * 1_000_000 / (3359 * 1 MiB)) = 596 us; + 80 us base = 676 us < 1200 us.
    let plan = ColdSlabAdmission::evaluate(budget, workload)
        .expect("canonical g15-01 SGNTEGRM + SkillEngram + SGNTMOE layout must be admitted");
    let free_fn_plan = admit_cold_slab(budget, workload).expect("free wrapper parity");
    assert_eq!(plan, free_fn_plan);
    assert_eq!(plan.three_tier.t0_vram_used_bytes, 3_696 * HALDA_MIB_BYTES);
    assert_eq!(plan.three_tier.t0_vram_free_bytes, 400 * HALDA_MIB_BYTES);
    assert_eq!(plan.three_tier.t1_ram_used_bytes, 5_120 * HALDA_MIB_BYTES);
    assert_eq!(plan.three_tier.t1_expert_count, 128);
    assert_eq!(plan.t2_sgntegrm_bytes, 16_384 * HALDA_MIB_BYTES);
    assert_eq!(plan.t2_skill_engram_bytes, 2_048 * HALDA_MIB_BYTES);
    assert_eq!(plan.t2_sgntmoe_cold_bytes, 12_288 * HALDA_MIB_BYTES);
    assert_eq!(plan.three_tier.t2_nvme_used_bytes, 30_720 * HALDA_MIB_BYTES);
    assert_eq!(plan.three_tier.engram_vram_bytes, 0);
    assert_eq!(plan.three_tier.engram_ram_bytes, 0);
    assert_eq!(plan.zram_weight_spill_bytes, 0);
    assert_eq!(plan.cold_expert_prefetch_us, 676);
    assert_eq!(plan.les_mtp_prefetch_slack_us, 524);

    // Optional SkillEngram = 0 B is admitted when SGNTEGRM and SGNTMOE are valid.
    let no_skill = ColdSlabWorkload {
        t2_skill_engram_bytes: 0,
        ..workload
    };
    let no_skill_plan =
        ColdSlabAdmission::evaluate(budget, no_skill).expect("zero SkillEngram must succeed");
    assert_eq!(no_skill_plan.t2_skill_engram_bytes, 0);
    assert_eq!(
        no_skill_plan.three_tier.t2_nvme_used_bytes,
        28_672 * HALDA_MIB_BYTES
    );

    // Exact Top-128 hot-expert cap boundary: 128 succeeds above; 129 rejects with Tier1HotExpertCapExceeded.
    let over_hot_cap = ColdSlabWorkload {
        t1_hot_expert_count: 129,
        ..workload
    };
    assert_eq!(
        ColdSlabAdmission::evaluate(budget, over_hot_cap),
        Err(ColdSlabError::Tier1HotExpertCapExceeded {
            requested_experts: 129,
            max_hot_experts: 128,
        })
    );

    // zram isolation guard: disabling t1_zram_isolated or spilling weight bytes into zram rejects.
    let unisolated_budget = ColdSlabBudget {
        t1_zram_isolated: false,
        ..budget
    };
    assert_eq!(
        ColdSlabAdmission::evaluate(unisolated_budget, workload),
        Err(ColdSlabError::ZramIsolationViolated {
            zram_isolated: false,
            zram_weight_spill_bytes: 0,
        })
    );
    let spilled_workload = ColdSlabWorkload {
        zram_weight_spill_bytes: HALDA_ENGRAM_PAGE_BYTES,
        ..workload
    };
    assert_eq!(
        ColdSlabAdmission::evaluate(budget, spilled_workload),
        Err(ColdSlabError::ZramIsolationViolated {
            zram_isolated: true,
            zram_weight_spill_bytes: HALDA_ENGRAM_PAGE_BYTES,
        })
    );

    // LES/MTP prefetch overlap exact boundary: 676 us inside 677 us succeeds (slack = 1 us);
    // 676 us inside 676 us rejects with LesMtpPrefetchExceedsWindow.
    let tight_les = ColdSlabBudget {
        les_mtp_overlap_window_us: 677,
        ..budget
    };
    let tight_plan =
        ColdSlabAdmission::evaluate(tight_les, workload).expect("1 us LES/MTP slack must succeed");
    assert_eq!(tight_plan.cold_expert_prefetch_us, 676);
    assert_eq!(tight_plan.les_mtp_prefetch_slack_us, 1);

    let equal_les = ColdSlabBudget {
        les_mtp_overlap_window_us: 676,
        ..budget
    };
    assert_eq!(
        ColdSlabAdmission::evaluate(equal_les, workload),
        Err(ColdSlabError::LesMtpPrefetchExceedsWindow {
            prefetch_us: 676,
            overlap_window_us: 676,
        })
    );

    // 4096-byte O_DIRECT alignment across SGNTEGRM, SkillEngram, SGNTMOE, and cold prefetch read.
    for unaligned in [
        ColdSlabWorkload {
            t2_sgntegrm_bytes: workload.t2_sgntegrm_bytes + 512,
            ..workload
        },
        ColdSlabWorkload {
            t2_skill_engram_bytes: 512,
            ..workload
        },
        ColdSlabWorkload {
            t2_sgntmoe_cold_bytes: workload.t2_sgntmoe_cold_bytes + 512,
            ..workload
        },
        ColdSlabWorkload {
            cold_expert_prefetch_bytes: 2_048,
            ..workload
        },
    ] {
        assert_eq!(
            ColdSlabAdmission::evaluate(budget, unaligned),
            Err(ColdSlabError::UnalignedColdSlab)
        );
    }

    // Exact prefetch == cold slab size succeeds when within window; prefetch > cold slab rejects.
    let exact_prefetch = ColdSlabWorkload {
        t2_sgntmoe_cold_bytes: 2 * HALDA_MIB_BYTES,
        cold_expert_prefetch_bytes: 2 * HALDA_MIB_BYTES,
        ..workload
    };
    let exact_prefetch_plan = ColdSlabAdmission::evaluate(budget, exact_prefetch)
        .expect("prefetch equal to cold slab size must succeed");
    assert_eq!(
        exact_prefetch_plan.t2_sgntmoe_cold_bytes,
        2 * HALDA_MIB_BYTES
    );

    // Invalid budget & workload boundaries.
    for bad_budget in [
        ColdSlabBudget {
            t1_max_hot_experts: 0,
            ..budget
        },
        ColdSlabBudget {
            les_mtp_overlap_window_us: 0,
            ..budget
        },
    ] {
        assert_eq!(
            ColdSlabAdmission::evaluate(bad_budget, workload),
            Err(ColdSlabError::InvalidColdSlabBudget)
        );
    }

    for bad_workload in [
        ColdSlabWorkload {
            t2_sgntegrm_bytes: 0,
            ..workload
        },
        ColdSlabWorkload {
            t2_sgntmoe_cold_bytes: 0,
            ..workload
        },
        ColdSlabWorkload {
            cold_expert_prefetch_bytes: 0,
            ..workload
        },
        ColdSlabWorkload {
            t2_sgntmoe_cold_bytes: HALDA_ENGRAM_PAGE_BYTES,
            cold_expert_prefetch_bytes: 2 * HALDA_ENGRAM_PAGE_BYTES,
            ..workload
        },
    ] {
        assert_eq!(
            ColdSlabAdmission::evaluate(budget, bad_workload),
            Err(ColdSlabError::InvalidColdSlabWorkload)
        );
    }

    // Underlying 3-tier errors propagate cleanly (for example Tier 0 VRAM overflow and Engram leak).
    let over_t0 = ColdSlabWorkload {
        t0_hot_experts_bytes: 2_048 * HALDA_MIB_BYTES,
        ..workload
    };
    assert_eq!(
        ColdSlabAdmission::evaluate(budget, over_t0),
        Err(ColdSlabError::ThreeTier(
            HaldaThreeTierError::Tier0VramExceeded {
                required_bytes: 5_232 * HALDA_MIB_BYTES,
                budget_bytes: G15_VRAM_BUDGET_BYTES,
            }
        ))
    );

    // Arithmetic overflow when summing SGNTEGRM + SkillEngram.
    let overflow_engram = ColdSlabWorkload {
        t2_sgntegrm_bytes: u64::MAX - (u64::MAX % HALDA_ENGRAM_PAGE_BYTES),
        t2_skill_engram_bytes: HALDA_ENGRAM_PAGE_BYTES,
        ..workload
    };
    assert_eq!(
        ColdSlabAdmission::evaluate(budget, overflow_engram),
        Err(ColdSlabError::ArithmeticOverflow)
    );

    // Display coverage for every ColdSlabError variant.
    for err in [
        ColdSlabError::ThreeTier(HaldaThreeTierError::InvalidBudget),
        ColdSlabError::InvalidColdSlabBudget,
        ColdSlabError::InvalidColdSlabWorkload,
        ColdSlabError::UnalignedColdSlab,
        ColdSlabError::Tier1HotExpertCapExceeded {
            requested_experts: 129,
            max_hot_experts: 128,
        },
        ColdSlabError::ZramIsolationViolated {
            zram_isolated: false,
            zram_weight_spill_bytes: 4096,
        },
        ColdSlabError::LesMtpPrefetchExceedsWindow {
            prefetch_us: 1200,
            overlap_window_us: 1200,
        },
        ColdSlabError::ArithmeticOverflow,
    ] {
        assert!(!format!("{err}").is_empty());
    }
}

#[test]
fn megakernel_occupancy_deadlock_and_doorbell_guard_oracle() {
    assert_eq!(SM86_SM_COUNT, 20);
    assert_eq!(SM86_MAX_ACTIVE_BLOCKS_PER_SM, 16);
    assert_eq!(SM86_MAX_PERSISTENT_BLOCKS, 320);

    // Canonical sm_86 exact cap (16 * 20 = 320 blocks) with AsymmetricDoorbellOnly -> admitted.
    let sm86_exact = MegakernelLaunchSpec {
        gpu_class: GpuComputeClass::GeForceAmpereSm86,
        sm_count: SM86_SM_COUNT,
        max_active_blocks_per_sm: SM86_MAX_ACTIVE_BLOCKS_PER_SM,
        requested_blocks: SM86_MAX_PERSISTENT_BLOCKS,
        doorbell_mode: MegakernelDoorbellMode::AsymmetricDoorbellOnly,
    };
    let ok_exact = MegakernelOccupancyGuard::evaluate(&sm86_exact);
    assert!(ok_exact.admitted);
    assert_eq!(ok_exact.assessment, Assessment::Satisfied);
    assert_eq!(ok_exact.max_concurrent_blocks, 320);
    assert_eq!(ok_exact.occupancy_headroom_blocks, 0);
    assert!(ok_exact.occupancy_safe);
    assert!(ok_exact.doorbell_safe);
    assert_eq!(ok_exact.reject_reason, None);

    // Half occupancy leaves 160 blocks of headroom.
    let half = MegakernelOccupancyGuard::evaluate(&MegakernelLaunchSpec {
        requested_blocks: 160,
        ..sm86_exact
    });
    assert!(half.admitted);
    assert_eq!(half.occupancy_headroom_blocks, 160);
    assert_eq!(half.reject_reason, None);

    // One block past max_active_blocks_per_sm * sm_count (321 > 320) -> deadlock rejection.
    let deadlock = MegakernelOccupancyGuard::evaluate(&MegakernelLaunchSpec {
        requested_blocks: 321,
        ..sm86_exact
    });
    assert!(!deadlock.admitted);
    assert_eq!(deadlock.assessment, Assessment::Variance(Variance::Broken));
    assert_eq!(deadlock.max_concurrent_blocks, 320);
    assert_eq!(deadlock.occupancy_headroom_blocks, 0);
    assert!(!deadlock.occupancy_safe);
    assert!(deadlock.doorbell_safe);
    assert_eq!(
        deadlock.reject_reason,
        Some(MegakernelRejectReason::OccupancyDeadlockRisk)
    );

    // PCIe GPU spin-polling is forbidden even when block count fits occupancy cap.
    let spin_poll = MegakernelOccupancyGuard::evaluate(&MegakernelLaunchSpec {
        doorbell_mode: MegakernelDoorbellMode::PcieGpuSpinPoll,
        ..sm86_exact
    });
    assert!(!spin_poll.admitted);
    assert_eq!(
        spin_poll.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
    assert!(spin_poll.occupancy_safe);
    assert!(!spin_poll.doorbell_safe);
    assert_eq!(
        spin_poll.reject_reason,
        Some(MegakernelRejectReason::PcieSpinPollForbidden)
    );

    // Claiming > 16 blocks/SM on GeForce Ampere sm_86 is rejected against hardware cap.
    let bad_sm86_cap = MegakernelOccupancyGuard::evaluate(&MegakernelLaunchSpec {
        max_active_blocks_per_sm: 17,
        requested_blocks: 320,
        ..sm86_exact
    });
    assert!(!bad_sm86_cap.admitted);
    assert_eq!(
        bad_sm86_cap.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
    assert!(!bad_sm86_cap.occupancy_safe);
    assert_eq!(
        bad_sm86_cap.reject_reason,
        Some(MegakernelRejectReason::Sm86HardwareOccupancyCapExceeded)
    );

    // Non-sm_86 GPU (for example 80 SMs * 32 blocks/SM = 2560) is allowed > 16 blocks/SM.
    let datacenter = MegakernelOccupancyGuard::evaluate(&MegakernelLaunchSpec {
        gpu_class: GpuComputeClass::UnthrottledOther,
        sm_count: 80,
        max_active_blocks_per_sm: 32,
        requested_blocks: 2_560,
        doorbell_mode: MegakernelDoorbellMode::AsymmetricDoorbellOnly,
    });
    assert!(datacenter.admitted);
    assert_eq!(datacenter.assessment, Assessment::Satisfied);
    assert_eq!(datacenter.max_concurrent_blocks, 2_560);
    assert_eq!(datacenter.occupancy_headroom_blocks, 0);

    // Zero geometry or u32 multiplication overflow -> Indeterminate(Unsupported) under N13.
    for invalid in [
        MegakernelLaunchSpec {
            sm_count: 0,
            ..sm86_exact
        },
        MegakernelLaunchSpec {
            max_active_blocks_per_sm: 0,
            ..sm86_exact
        },
        MegakernelLaunchSpec {
            requested_blocks: 0,
            ..sm86_exact
        },
        MegakernelLaunchSpec {
            gpu_class: GpuComputeClass::UnthrottledOther,
            sm_count: u32::MAX,
            max_active_blocks_per_sm: 2,
            requested_blocks: 1,
            doorbell_mode: MegakernelDoorbellMode::AsymmetricDoorbellOnly,
        },
    ] {
        let rep = MegakernelOccupancyGuard::evaluate(&invalid);
        assert!(!rep.admitted);
        assert_eq!(
            rep.assessment,
            Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unsupported))
        );
        assert!(!rep.occupancy_safe);
        assert_eq!(
            rep.reject_reason,
            Some(MegakernelRejectReason::InvalidLaunchGeometry)
        );
    }
}

fn healthy_edge_sample<'a>(
    phase: SiliconPhase,
    observed_sm_mhz: u32,
    fclk_mhz: u32,
    priority: u8,
) -> EdgeSiliconSample<'a> {
    EdgeSiliconSample {
        silicon: SiliconSample {
            requested_phase: phase,
            smu_pm_table_version: RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
            smu_clocks: Some(valid_smu(fclk_mhz)),
            observed_sm_clock_mhz: Some(observed_sm_mhz),
            health_signal: SiliconHealthSignal::Healthy,
        },
        amd_pstate_epp: Some("performance\n"),
        poller_scheduling: Some(PollerSchedulingPolicy::SchedFifo { priority }),
    }
}

#[test]
fn edge_silicon_governor_fabric_clock_and_sched_fifo_oracle() {
    assert_eq!(G15_STEADY_DECODE_SM_CLOCK_MHZ, 1_350);
    assert_eq!(G15_PREFILL_BURST_SM_CLOCK_MHZ, 1_695);
    assert_eq!(G15_FABRIC_LOCK_FCLK_MHZ, 1_600);
    assert_eq!(SCHED_FIFO_MIN_PRIORITY, 1);
    assert_eq!(SCHED_FIFO_MAX_PRIORITY, 99);
    assert_eq!(DEFAULT_POLLER_FIFO_MIN_PRIORITY, 50);
    assert_eq!(DEFAULT_POLLER_FIFO_MAX_PRIORITY, 90);

    let mut gov = EdgeSiliconGovernor::new(EdgeSiliconGovernorConfig::default());
    assert_eq!(gov.sm_clock_floor_mhz(), 1_350);
    assert_eq!(gov.health_status(), SiliconHealthStatus::Healthy);

    // 1. Steady decode at 1350 MHz, 1600 MHz FCLK, amd-pstate-epp=performance, SCHED_FIFO at min/max bounds.
    let dec_min = step_edge_silicon_governor(
        &mut gov,
        &healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 50),
    );
    assert!(dec_min.admitted);
    assert_eq!(dec_min.assessment, Assessment::Satisfied);
    assert_eq!(
        dec_min.silicon_decision.directive.target_sm_clock_mhz,
        1_350
    );
    assert_eq!(dec_min.silicon_decision.directive.target_fclk_mhz, 1_600);
    assert!(dec_min.amd_pstate_epp_performance);
    assert!(dec_min.fclk_locked);
    assert!(dec_min.poller_sched_fifo_admitted);

    let dec_max = gov.step(&healthy_edge_sample(
        SiliconPhase::Prefill,
        1_695,
        1_600,
        90,
    ));
    assert!(dec_max.admitted);
    assert_eq!(dec_max.assessment, Assessment::Satisfied);
    assert_eq!(
        dec_max.silicon_decision.directive.target_sm_clock_mhz,
        1_695
    );
    assert_eq!(dec_max.silicon_decision.directive.target_fclk_mhz, 1_600);

    // 2. Reject non-performance amd-pstate-epp, FCLK < 1600 MHz (even in DecodeKnee),
    //    observed SM clock < floor (1349 < 1350), SCHED_OTHER, and out-of-range SCHED_FIFO priorities.
    let bad_epp = gov.step(&EdgeSiliconSample {
        amd_pstate_epp: Some("balance_performance"),
        ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60)
    });
    assert!(!bad_epp.admitted);
    assert_eq!(
        bad_epp.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
    assert!(!bad_epp.amd_pstate_epp_performance);
    assert!(bad_epp.fclk_locked);
    assert!(bad_epp.poller_sched_fifo_admitted);

    let bad_fclk = gov.step(&healthy_edge_sample(
        SiliconPhase::DecodeKnee,
        1_350,
        1_599,
        60,
    ));
    assert!(!bad_fclk.admitted);
    assert_eq!(
        bad_fclk.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
    assert!(bad_fclk.amd_pstate_epp_performance);
    assert!(!bad_fclk.fclk_locked);
    assert!(bad_fclk.poller_sched_fifo_admitted);

    let low_sm = gov.step(&healthy_edge_sample(
        SiliconPhase::DecodeKnee,
        1_349,
        1_600,
        60,
    ));
    assert!(!low_sm.admitted);
    assert_eq!(
        low_sm.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );

    let sched_other = gov.step(&EdgeSiliconSample {
        poller_scheduling: Some(PollerSchedulingPolicy::SchedOther),
        ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60)
    });
    assert!(!sched_other.admitted);
    assert_eq!(
        sched_other.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
    assert!(!sched_other.poller_sched_fifo_admitted);

    for bad_prio in [0u8, 49, 91, 99] {
        let out_of_range = gov.step(&healthy_edge_sample(
            SiliconPhase::DecodeKnee,
            1_350,
            1_600,
            bad_prio,
        ));
        assert!(!out_of_range.admitted);
        assert_eq!(
            out_of_range.assessment,
            Assessment::Variance(Variance::ValueDiffers)
        );
        assert!(!out_of_range.poller_sched_fifo_admitted);
    }

    // 3. Hardware health fault ratchets floor monotonically (+45 MHz: 1350 -> 1395) and raises Variance::Broken.
    let fault = gov.step(&EdgeSiliconSample {
        silicon: SiliconSample {
            health_signal: SiliconHealthSignal::AbftBitFlip,
            ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60).silicon
        },
        ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60)
    });
    assert!(!fault.admitted);
    assert_eq!(fault.assessment, Assessment::Variance(Variance::Broken));
    assert_eq!(gov.sm_clock_floor_mhz(), 1_395);
    assert_eq!(gov.health_status(), SiliconHealthStatus::Ratcheted);
    assert_eq!(fault.silicon_decision.directive.target_sm_clock_mhz, 1_395);
    assert_eq!(fault.silicon_decision.ratchet_steps, 1);

    // After ratcheting to 1395 MHz, steady decode at 1395 MHz is admitted again while 1350 MHz is rejected.
    let below_ratchet = gov.step(&healthy_edge_sample(
        SiliconPhase::DecodeKnee,
        1_350,
        1_600,
        60,
    ));
    assert!(!below_ratchet.admitted);
    assert_eq!(
        below_ratchet.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
    let at_ratchet = gov.step(&healthy_edge_sample(
        SiliconPhase::DecodeKnee,
        1_395,
        1_600,
        60,
    ));
    assert!(at_ratchet.admitted);
    assert_eq!(at_ratchet.assessment, Assessment::Satisfied);

    // Severe fault quarantines permanently until operator reset.
    let severe = gov.step(&EdgeSiliconSample {
        silicon: SiliconSample {
            health_signal: SiliconHealthSignal::NonEccPageBitRot,
            ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_440, 1_600, 60).silicon
        },
        ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_440, 1_600, 60)
    });
    assert!(!severe.admitted);
    assert_eq!(severe.assessment, Assessment::Variance(Variance::Broken));
    assert_eq!(gov.health_status(), SiliconHealthStatus::Quarantined);
    let still_quarantined = gov.step(&healthy_edge_sample(
        SiliconPhase::DecodeKnee,
        1_695,
        1_600,
        60,
    ));
    assert!(!still_quarantined.admitted);
    assert_eq!(
        still_quarantined.assessment,
        Assessment::Variance(Variance::Broken)
    );

    // 4. N13 Indeterminate preservation on missing EPP, poller policy, SMU clocks, or bad SMU ABI / config bounds.
    let mut fresh = EdgeSiliconGovernor::new(EdgeSiliconGovernorConfig::default());
    for missing in [
        EdgeSiliconSample {
            amd_pstate_epp: None,
            ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60)
        },
        EdgeSiliconSample {
            amd_pstate_epp: Some("  \n"),
            ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60)
        },
        EdgeSiliconSample {
            poller_scheduling: None,
            ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60)
        },
        EdgeSiliconSample {
            silicon: SiliconSample {
                smu_clocks: None,
                ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60).silicon
            },
            ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60)
        },
    ] {
        let rep = fresh.step(&missing);
        assert!(!rep.admitted);
        assert_eq!(
            rep.assessment,
            Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
        );
    }

    let bad_abi = fresh.step(&EdgeSiliconSample {
        silicon: SiliconSample {
            smu_pm_table_version: 0x0040_0004,
            ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60).silicon
        },
        ..healthy_edge_sample(SiliconPhase::DecodeKnee, 1_350, 1_600, 60)
    });
    assert!(!bad_abi.admitted);
    assert_eq!(
        bad_abi.assessment,
        Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unsupported))
    );

    for bad_cfg in [
        EdgeSiliconGovernorConfig {
            min_poller_fifo_priority: 0,
            ..EdgeSiliconGovernorConfig::default()
        },
        EdgeSiliconGovernorConfig {
            max_poller_fifo_priority: 100,
            ..EdgeSiliconGovernorConfig::default()
        },
        EdgeSiliconGovernorConfig {
            min_poller_fifo_priority: 80,
            max_poller_fifo_priority: 70,
            ..EdgeSiliconGovernorConfig::default()
        },
    ] {
        let mut invalid_gov = EdgeSiliconGovernor::new(bad_cfg);
        let rep = invalid_gov.step(&healthy_edge_sample(
            SiliconPhase::DecodeKnee,
            1_350,
            1_600,
            75,
        ));
        assert!(!rep.admitted);
        assert!(!rep.poller_sched_fifo_admitted);
        assert_eq!(
            rep.assessment,
            Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unsupported))
        );
    }
}

fn valid_zen3_four_pillar_obs() -> ManyBodyInterferenceObservation {
    ManyBodyInterferenceObservation {
        dram_channels: Some(1),
        cpu_microarch: Some(HostCpuMicroarch::AmdZen3),
        lsf_stream_op: Some(NonTemporalStreamOp::Vmovntdqa),
        lsf_enabled: true,
        rcl_enabled: true,
        cows_enabled: true,
        cows_kernel: Some(CowsTreeKernel::Fp32BushyTreeWy),
        cows_max_tree_depth: Some(MAX_COWS_TREE_DEPTH),
        lar_enabled: true,
    }
}

#[test]
fn many_body_silicon_interference_guard_oracle() {
    assert_eq!(MAX_COWS_TREE_DEPTH, 4);

    // 1. Canonical single-channel AMD Zen 3 with all four pillars (LSF + RCL + COWS + LAR)
    //    and depth 1..=4 -> Satisfied, admitted = true.
    for depth in 1..=MAX_COWS_TREE_DEPTH {
        let rep = ManyBodyInterferenceGuard::evaluate(&ManyBodyInterferenceObservation {
            cows_max_tree_depth: Some(depth),
            ..valid_zen3_four_pillar_obs()
        });
        assert!(rep.admitted);
        assert_eq!(rep.assessment, Assessment::Satisfied);
        assert!(rep.lsf_valid);
        assert!(rep.cows_valid);
        assert!(rep.single_channel_lar_rcl_active);
        assert_eq!(rep.reject_reason, None);
    }

    // 2. Single-channel Intel Core + PrefetchNta with all four pillars -> Satisfied.
    let intel_ok = ManyBodyInterferenceGuard::evaluate(&ManyBodyInterferenceObservation {
        cpu_microarch: Some(HostCpuMicroarch::IntelCore),
        lsf_stream_op: Some(NonTemporalStreamOp::PrefetchNta),
        ..valid_zen3_four_pillar_obs()
    });
    assert!(intel_ok.admitted);
    assert_eq!(intel_ok.assessment, Assessment::Satisfied);
    assert!(intel_ok.lsf_valid);
    assert!(intel_ok.cows_valid);
    assert!(intel_ok.single_channel_lar_rcl_active);
    assert_eq!(intel_ok.reject_reason, None);

    // 3. Reject AmdZen3 + PrefetchNta, IntelCore + Vmovntdqa, and TemporalDefault when LSF enabled
    //    as Assessment::Variance(Variance::ValueDiffers).
    for bad_lsf in [
        ManyBodyInterferenceObservation {
            cpu_microarch: Some(HostCpuMicroarch::AmdZen3),
            lsf_stream_op: Some(NonTemporalStreamOp::PrefetchNta),
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            cpu_microarch: Some(HostCpuMicroarch::IntelCore),
            lsf_stream_op: Some(NonTemporalStreamOp::Vmovntdqa),
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            lsf_stream_op: Some(NonTemporalStreamOp::TemporalDefault),
            ..valid_zen3_four_pillar_obs()
        },
    ] {
        let rep = ManyBodyInterferenceGuard::evaluate(&bad_lsf);
        assert!(!rep.admitted);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::ValueDiffers));
        assert!(!rep.lsf_valid);
        assert_eq!(
            rep.reject_reason,
            Some(ManyBodyRejectReason::IncompatibleLsfStreamOp)
        );
    }

    // 4. Reject invalid COWS configs (SequentialFallback, depth == 0, depth == 5 > 4)
    //    as Assessment::Variance(Variance::ValueDiffers).
    for bad_cows in [
        ManyBodyInterferenceObservation {
            cows_kernel: Some(CowsTreeKernel::SequentialFallback),
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            cows_max_tree_depth: Some(0),
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            cows_max_tree_depth: Some(MAX_COWS_TREE_DEPTH + 1),
            ..valid_zen3_four_pillar_obs()
        },
    ] {
        let rep = ManyBodyInterferenceGuard::evaluate(&bad_cows);
        assert!(!rep.admitted);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::ValueDiffers));
        assert!(!rep.cows_valid);
        assert_eq!(
            rep.reject_reason,
            Some(ManyBodyRejectReason::InvalidCowsTreeConfig)
        );
    }

    // 5. On dram_channels == 1, activating LAR + RCL without BOTH valid LSF and COWS
    //    returns Assessment::Variance(Variance::Broken) (admitted = false).
    for collapse in [
        ManyBodyInterferenceObservation {
            lsf_enabled: false,
            lsf_stream_op: None,
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            cows_enabled: false,
            cows_kernel: None,
            cows_max_tree_depth: None,
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            lsf_enabled: false,
            lsf_stream_op: None,
            cows_enabled: false,
            cows_kernel: None,
            cows_max_tree_depth: None,
            ..valid_zen3_four_pillar_obs()
        },
    ] {
        let rep = ManyBodyInterferenceGuard::evaluate(&collapse);
        assert!(!rep.admitted);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::Broken));
        assert!(rep.single_channel_lar_rcl_active);
        assert_eq!(
            rep.reject_reason,
            Some(ManyBodyRejectReason::SingleChannelManyBodyCollapse)
        );
    }

    // 6. Dual-channel DRAM (dram_channels == 2) or single-channel with only one of LAR/RCL
    //    does not trigger single-channel LAR+RCL collapse -> Satisfied.
    for safe_non_collapse in [
        ManyBodyInterferenceObservation {
            dram_channels: Some(2),
            lsf_enabled: false,
            lsf_stream_op: None,
            cows_enabled: false,
            cows_kernel: None,
            cows_max_tree_depth: None,
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            lar_enabled: false,
            lsf_enabled: false,
            lsf_stream_op: None,
            cows_enabled: false,
            cows_kernel: None,
            cows_max_tree_depth: None,
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            rcl_enabled: false,
            lsf_enabled: false,
            lsf_stream_op: None,
            cows_enabled: false,
            cows_kernel: None,
            cows_max_tree_depth: None,
            ..valid_zen3_four_pillar_obs()
        },
    ] {
        let rep = ManyBodyInterferenceGuard::evaluate(&safe_non_collapse);
        assert!(rep.admitted);
        assert_eq!(rep.assessment, Assessment::Satisfied);
        assert!(!rep.single_channel_lar_rcl_active);
        assert_eq!(rep.reject_reason, None);
    }

    // 7. Missing telemetry (None) -> Assessment::Indeterminate(Unavailable), never Variance (N13).
    for missing in [
        ManyBodyInterferenceObservation {
            dram_channels: None,
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            cpu_microarch: None,
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            lsf_stream_op: None,
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            cows_kernel: None,
            ..valid_zen3_four_pillar_obs()
        },
        ManyBodyInterferenceObservation {
            cows_max_tree_depth: None,
            ..valid_zen3_four_pillar_obs()
        },
    ] {
        let rep = ManyBodyInterferenceGuard::evaluate(&missing);
        assert!(!rep.admitted);
        assert!(!rep.lsf_valid);
        assert!(!rep.cows_valid);
        assert_eq!(
            rep.single_channel_lar_rcl_active,
            missing.dram_channels == Some(1) && missing.cpu_microarch.is_some()
        );
        assert_eq!(
            rep.assessment,
            Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
        );
        assert_eq!(
            rep.reject_reason,
            Some(ManyBodyRejectReason::MissingOrInvalidTelemetry)
        );
    }

    // 8. Zero DRAM channels -> Assessment::Indeterminate(Unsupported) (N13).
    let zero_ch = ManyBodyInterferenceGuard::evaluate(&ManyBodyInterferenceObservation {
        dram_channels: Some(0),
        ..valid_zen3_four_pillar_obs()
    });
    assert!(!zero_ch.admitted);
    assert!(!zero_ch.lsf_valid);
    assert!(!zero_ch.cows_valid);
    assert!(!zero_ch.single_channel_lar_rcl_active);
    assert_eq!(
        zero_ch.assessment,
        Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unsupported))
    );
    assert_eq!(
        zero_ch.reject_reason,
        Some(ManyBodyRejectReason::MissingOrInvalidTelemetry)
    );
}

fn valid_private_mesh_endpoint_obs() -> MeshEndpointObservation {
    MeshEndpointObservation {
        bind_address: Some(IpAddr::V6(
            "fd4e:6f6d:6f73:1::2".parse().expect("valid wg-nomos ula"),
        )),
        credential_mode_octal: Some(MESH_CREDENTIAL_MODE_READ_ONLY),
        token_entropy_bytes: Some(MESH_MIN_TOKEN_ENTROPY_BYTES),
        token_passed_via_cli_argv: Some(false),
        idle_unload_secs: Some(300),
        vram_free_mib: Some(MESH_MIN_VRAM_FREE_MIB),
        parked_vram_used_mib: None,
    }
}

#[test]
fn mesh_endpoint_admission_and_idle_park_oracle() {
    assert_eq!(MESH_CREDENTIAL_MODE_READ_ONLY, 0o400);
    assert_eq!(MESH_CREDENTIAL_MODE_READ_WRITE, 0o600);
    assert_eq!(MESH_MIN_TOKEN_ENTROPY_BYTES, 32);
    assert_eq!(MESH_IDLE_UNLOAD_MIN_SECS, 30);
    assert_eq!(MESH_IDLE_UNLOAD_MAX_SECS, 3_600);
    assert_eq!(MESH_MIN_VRAM_FREE_MIB, 256);

    // 1. Exhaustive IPv4 / IPv6 address classification boundaries.
    for wildcard in [
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    ] {
        assert_eq!(classify_bind_address(wildcard), BindAddressClass::Wildcard);
    }
    for loopback in [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V4(Ipv4Addr::new(127, 0, 0, 0)),
        IpAddr::V4(Ipv4Addr::new(127, 255, 255, 254)),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ] {
        assert_eq!(classify_bind_address(loopback), BindAddressClass::Loopback);
    }
    for private_mesh in [
        IpAddr::V4(Ipv4Addr::new(10, 77, 0, 0)),
        IpAddr::V4(Ipv4Addr::new(10, 77, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(10, 77, 0, 255)),
        IpAddr::V6("fc00::1".parse().expect("valid fc00")),
        IpAddr::V6("fd4e:6f6d:6f73:1::2".parse().expect("valid ula")),
        IpAddr::V6("fdff:ffff::1".parse().expect("valid fdff")),
    ] {
        assert_eq!(
            classify_bind_address(private_mesh),
            BindAddressClass::PrivateEncryptedMesh
        );
    }
    for unapproved in [
        IpAddr::V4(Ipv4Addr::new(0, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(126, 255, 255, 255)),
        IpAddr::V4(Ipv4Addr::new(128, 0, 0, 0)),
        IpAddr::V4(Ipv4Addr::new(100, 63, 255, 255)),
        IpAddr::V4(Ipv4Addr::new(100, 64, 0, 0)),
        IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(100, 100, 100, 100)),
        IpAddr::V4(Ipv4Addr::new(100, 127, 255, 255)),
        IpAddr::V4(Ipv4Addr::new(100, 128, 0, 0)),
        IpAddr::V4(Ipv4Addr::new(99, 64, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(101, 64, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(10, 76, 255, 255)),
        IpAddr::V4(Ipv4Addr::new(10, 77, 1, 0)),
        IpAddr::V4(Ipv4Addr::new(10, 78, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(11, 77, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(192, 168, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
        IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
        IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
        IpAddr::V6("fbff::1".parse().expect("valid fbff")),
        IpAddr::V6("fe00::1".parse().expect("valid fe00")),
        IpAddr::V6("fe80::1".parse().expect("valid fe80")),
        IpAddr::V6("2001:db8::1".parse().expect("valid 2001:db8")),
        IpAddr::V6("::ffff:127.0.0.1".parse().expect("valid v4mapped")),
        IpAddr::V6("::ffff:100.64.0.1".parse().expect("valid v4mapped mesh")),
    ] {
        assert_eq!(
            classify_bind_address(unapproved),
            BindAddressClass::UnapprovedExposure
        );
    }

    // 2. Wildcard binds ALWAYS return Assessment::Variance(Variance::Broken), even with partial telemetry.
    for wildcard in [
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    ] {
        for obs in [
            MeshEndpointObservation {
                bind_address: Some(wildcard),
                ..valid_private_mesh_endpoint_obs()
            },
            MeshEndpointObservation {
                bind_address: Some(wildcard),
                credential_mode_octal: None,
                token_entropy_bytes: None,
                token_passed_via_cli_argv: None,
                idle_unload_secs: None,
                vram_free_mib: None,
                parked_vram_used_mib: None,
            },
        ] {
            let rep = MeshEndpointAdmission::evaluate(&obs);
            assert!(!rep.admitted);
            assert_eq!(rep.assessment, Assessment::Variance(Variance::Broken));
            assert_eq!(rep.address_class, Some(BindAddressClass::Wildcard));
            assert!(!rep.auth_required);
            assert!(!rep.auth_valid);
            assert!(!rep.idle_unload_valid);
            assert!(!rep.vram_ready);
            assert_eq!(
                rep.reject_reason,
                Some(MeshEndpointRejectReason::WildcardBindForbidden)
            );
        }
    }

    // 3. Unapproved LAN / CGNAT / public unicast ALWAYS return Assessment::Variance(Variance::Broken).
    for unapproved in [
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
        IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
        IpAddr::V4(Ipv4Addr::new(10, 77, 1, 1)),
        IpAddr::V4(Ipv4Addr::new(100, 63, 255, 255)),
        IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(100, 127, 255, 254)),
        IpAddr::V6("2001:db8::1".parse().expect("valid 2001")),
    ] {
        let rep = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
            bind_address: Some(unapproved),
            credential_mode_octal: None,
            token_entropy_bytes: None,
            token_passed_via_cli_argv: None,
            idle_unload_secs: None,
            vram_free_mib: None,
            parked_vram_used_mib: None,
        });
        assert!(!rep.admitted);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::Broken));
        assert_eq!(
            rep.address_class,
            Some(BindAddressClass::UnapprovedExposure)
        );
        assert!(!rep.auth_required);
        assert!(!rep.auth_valid);
        assert!(!rep.idle_unload_valid);
        assert!(!rep.vram_ready);
        assert_eq!(
            rep.reject_reason,
            Some(MeshEndpointRejectReason::UnapprovedBindExposure)
        );
    }

    // 4. Loopback local mode: admitted without credentials when idle_unload in 30..=3600
    //    and either vram_free_mib >= 256 or parked_vram_used_mib == 0.
    for addr in [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V4(Ipv4Addr::new(127, 0, 1, 1)),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ] {
        for idle in [MESH_IDLE_UNLOAD_MIN_SECS, 300, MESH_IDLE_UNLOAD_MAX_SECS] {
            let active_local = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
                bind_address: Some(addr),
                credential_mode_octal: None,
                token_entropy_bytes: None,
                token_passed_via_cli_argv: None,
                idle_unload_secs: Some(idle),
                vram_free_mib: Some(MESH_MIN_VRAM_FREE_MIB),
                parked_vram_used_mib: None,
            });
            assert!(active_local.admitted);
            assert_eq!(active_local.assessment, Assessment::Satisfied);
            assert_eq!(active_local.address_class, Some(BindAddressClass::Loopback));
            assert!(!active_local.auth_required);
            assert!(active_local.auth_valid);
            assert!(active_local.idle_unload_valid);
            assert!(active_local.vram_ready);
            assert_eq!(active_local.reject_reason, None);
        }

        // Loopback idle-parked with 0 MiB used VRAM is admitted even with 0 MiB or None vram_free_mib.
        for free_opt in [None, Some(0), Some(128)] {
            let parked_local = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
                bind_address: Some(addr),
                credential_mode_octal: None,
                token_entropy_bytes: None,
                token_passed_via_cli_argv: Some(false),
                idle_unload_secs: Some(300),
                vram_free_mib: free_opt,
                parked_vram_used_mib: Some(0),
            });
            assert!(parked_local.admitted);
            assert_eq!(parked_local.assessment, Assessment::Satisfied);
            assert!(parked_local.vram_ready);
            assert_eq!(parked_local.reject_reason, None);
        }
    }

    // Loopback rejects idle_unload outside 30..=3600 and vram_free_mib < 256 when not parked.
    for bad_idle in [
        0,
        MESH_IDLE_UNLOAD_MIN_SECS - 1,
        MESH_IDLE_UNLOAD_MAX_SECS + 1,
    ] {
        let rep = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
            bind_address: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            credential_mode_octal: None,
            token_entropy_bytes: None,
            token_passed_via_cli_argv: None,
            idle_unload_secs: Some(bad_idle),
            vram_free_mib: Some(MESH_MIN_VRAM_FREE_MIB),
            parked_vram_used_mib: None,
        });
        assert!(!rep.admitted);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::ValueDiffers));
        assert!(!rep.auth_required);
        assert!(rep.auth_valid);
        assert!(!rep.idle_unload_valid);
        assert!(rep.vram_ready);
        assert_eq!(
            rep.reject_reason,
            Some(MeshEndpointRejectReason::InvalidIdleUnloadWindow)
        );
    }

    for unparked in [None, Some(1), Some(512)] {
        let low_vram = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
            bind_address: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            credential_mode_octal: None,
            token_entropy_bytes: None,
            token_passed_via_cli_argv: None,
            idle_unload_secs: Some(300),
            vram_free_mib: Some(MESH_MIN_VRAM_FREE_MIB - 1),
            parked_vram_used_mib: unparked,
        });
        assert!(!low_vram.admitted);
        assert_eq!(
            low_vram.assessment,
            Assessment::Variance(Variance::ValueDiffers)
        );
        assert!(!low_vram.auth_required);
        assert!(low_vram.auth_valid);
        assert!(low_vram.idle_unload_valid);
        assert!(!low_vram.vram_ready);
        assert_eq!(
            low_vram.reject_reason,
            Some(MeshEndpointRejectReason::InsufficientVramHeadroom)
        );
    }

    // Loopback rejects token_passed_via_cli_argv == Some(true) as Variance::Broken.
    let loopback_argv = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
        bind_address: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        credential_mode_octal: None,
        token_entropy_bytes: None,
        token_passed_via_cli_argv: Some(true),
        idle_unload_secs: Some(300),
        vram_free_mib: Some(512),
        parked_vram_used_mib: Some(0),
    });
    assert!(!loopback_argv.admitted);
    assert_eq!(
        loopback_argv.assessment,
        Assessment::Variance(Variance::Broken)
    );
    assert!(!loopback_argv.auth_required);
    assert!(!loopback_argv.auth_valid);
    assert!(!loopback_argv.idle_unload_valid);
    assert!(!loopback_argv.vram_ready);
    assert_eq!(
        loopback_argv.reject_reason,
        Some(MeshEndpointRejectReason::TokenInCliArgvForbidden)
    );

    // 5. Private encrypted mesh: admitted strictly across wg-nomos WireGuard ULA (fc00::/7) and 10.77.0.0/24
    //    for both 0o400 and 0o600, entropy >= 32, cli_argv == false, idle in 30..=3600, vram >= 256.
    for addr in [
        IpAddr::V4(Ipv4Addr::new(10, 77, 0, 2)),
        IpAddr::V6("fc00::1".parse().expect("valid fc00")),
        IpAddr::V6("fd4e:6f6d:6f73:1::2".parse().expect("valid ula")),
    ] {
        for mode in [
            MESH_CREDENTIAL_MODE_READ_ONLY,
            MESH_CREDENTIAL_MODE_READ_WRITE,
        ] {
            let ok = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
                bind_address: Some(addr),
                credential_mode_octal: Some(mode),
                ..valid_private_mesh_endpoint_obs()
            });
            assert!(ok.admitted);
            assert_eq!(ok.assessment, Assessment::Satisfied);
            assert_eq!(
                ok.address_class,
                Some(BindAddressClass::PrivateEncryptedMesh)
            );
            assert!(ok.auth_required);
            assert!(ok.auth_valid);
            assert!(ok.idle_unload_valid);
            assert!(ok.vram_ready);
            assert_eq!(ok.reject_reason, None);
        }
    }

    // Private mesh: token_passed_via_cli_argv == Some(true) -> Variance::Broken (always).
    let mesh_argv = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
        token_passed_via_cli_argv: Some(true),
        ..valid_private_mesh_endpoint_obs()
    });
    assert!(!mesh_argv.admitted);
    assert_eq!(mesh_argv.assessment, Assessment::Variance(Variance::Broken));
    assert!(mesh_argv.auth_required);
    assert!(!mesh_argv.auth_valid);
    assert!(!mesh_argv.idle_unload_valid);
    assert!(!mesh_argv.vram_ready);
    assert_eq!(
        mesh_argv.reject_reason,
        Some(MeshEndpointRejectReason::TokenInCliArgvForbidden)
    );

    // Private mesh: unsafe credential modes (any group/other/exec/special bit or 0o000)
    // -> Variance::MetadataDiffers(MetadataField::Mode). Kills SM-GOVERNOR-007.
    for bad_mode in [
        0o000, 0o200, 0o440, 0o444, 0o604, 0o640, 0o644, 0o660, 0o666, 0o700, 0o755, 0o4400,
        0o2600, 0o1600,
    ] {
        let rep = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
            credential_mode_octal: Some(bad_mode),
            ..valid_private_mesh_endpoint_obs()
        });
        assert!(!rep.admitted);
        assert_eq!(
            rep.assessment,
            Assessment::Variance(Variance::MetadataDiffers(MetadataField::Mode))
        );
        assert!(rep.auth_required);
        assert!(!rep.auth_valid);
        assert_eq!(
            rep.reject_reason,
            Some(MeshEndpointRejectReason::UnsafeCredentialMode)
        );
    }

    // Private mesh: insufficient token entropy (< 32 bytes) -> Variance::ValueDiffers.
    for bad_entropy in [0, 16, MESH_MIN_TOKEN_ENTROPY_BYTES - 1] {
        let rep = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
            token_entropy_bytes: Some(bad_entropy),
            ..valid_private_mesh_endpoint_obs()
        });
        assert!(!rep.admitted);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::ValueDiffers));
        assert!(rep.auth_required);
        assert!(!rep.auth_valid);
        assert_eq!(
            rep.reject_reason,
            Some(MeshEndpointRejectReason::InsufficientTokenEntropy)
        );
    }

    // Private mesh: idle_unload_secs outside 30..=3600 -> Variance::ValueDiffers.
    for bad_idle in [
        0,
        MESH_IDLE_UNLOAD_MIN_SECS - 1,
        MESH_IDLE_UNLOAD_MAX_SECS + 1,
    ] {
        let rep = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
            idle_unload_secs: Some(bad_idle),
            ..valid_private_mesh_endpoint_obs()
        });
        assert!(!rep.admitted);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::ValueDiffers));
        assert!(rep.auth_valid);
        assert!(!rep.idle_unload_valid);
        assert_eq!(
            rep.reject_reason,
            Some(MeshEndpointRejectReason::InvalidIdleUnloadWindow)
        );
    }

    // Private mesh: vram_free_mib < 256 -> Variance::ValueDiffers even if parked_vram_used_mib == Some(0).
    let mesh_low_vram = MeshEndpointAdmission::evaluate(&MeshEndpointObservation {
        vram_free_mib: Some(MESH_MIN_VRAM_FREE_MIB - 1),
        parked_vram_used_mib: Some(0),
        ..valid_private_mesh_endpoint_obs()
    });
    assert!(!mesh_low_vram.admitted);
    assert_eq!(
        mesh_low_vram.assessment,
        Assessment::Variance(Variance::ValueDiffers)
    );
    assert!(mesh_low_vram.auth_valid);
    assert!(mesh_low_vram.idle_unload_valid);
    assert!(!mesh_low_vram.vram_ready);
    assert_eq!(
        mesh_low_vram.reject_reason,
        Some(MeshEndpointRejectReason::InsufficientVramHeadroom)
    );

    // 6. Missing telemetry (None) -> Assessment::Indeterminate(Unavailable), never Variance (N13).
    for (missing, expected_auth_required) in [
        (
            MeshEndpointObservation {
                bind_address: None,
                ..valid_private_mesh_endpoint_obs()
            },
            false,
        ),
        (
            MeshEndpointObservation {
                credential_mode_octal: None,
                ..valid_private_mesh_endpoint_obs()
            },
            true,
        ),
        (
            MeshEndpointObservation {
                token_entropy_bytes: None,
                ..valid_private_mesh_endpoint_obs()
            },
            true,
        ),
        (
            MeshEndpointObservation {
                token_passed_via_cli_argv: None,
                ..valid_private_mesh_endpoint_obs()
            },
            true,
        ),
        (
            MeshEndpointObservation {
                idle_unload_secs: None,
                ..valid_private_mesh_endpoint_obs()
            },
            true,
        ),
        (
            MeshEndpointObservation {
                vram_free_mib: None,
                parked_vram_used_mib: Some(0),
                ..valid_private_mesh_endpoint_obs()
            },
            true,
        ),
        (
            MeshEndpointObservation {
                bind_address: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                credential_mode_octal: None,
                token_entropy_bytes: None,
                token_passed_via_cli_argv: None,
                idle_unload_secs: None,
                vram_free_mib: Some(512),
                parked_vram_used_mib: None,
            },
            false,
        ),
        (
            MeshEndpointObservation {
                bind_address: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                credential_mode_octal: None,
                token_entropy_bytes: None,
                token_passed_via_cli_argv: None,
                idle_unload_secs: Some(300),
                vram_free_mib: None,
                parked_vram_used_mib: None,
            },
            false,
        ),
        (
            MeshEndpointObservation {
                bind_address: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                credential_mode_octal: None,
                token_entropy_bytes: None,
                token_passed_via_cli_argv: None,
                idle_unload_secs: Some(300),
                vram_free_mib: None,
                parked_vram_used_mib: Some(128),
            },
            false,
        ),
    ] {
        let rep = MeshEndpointAdmission::evaluate(&missing);
        assert!(!rep.admitted);
        assert_eq!(rep.auth_required, expected_auth_required);
        assert!(!rep.auth_valid);
        assert!(!rep.idle_unload_valid);
        assert!(!rep.vram_ready);
        assert_eq!(
            rep.assessment,
            Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
        );
        assert_eq!(
            rep.reject_reason,
            Some(MeshEndpointRejectReason::MissingTelemetry)
        );
    }
}

#[test]
fn moiric_ratchet_and_realm_custody_oracle() {
    let base_ok = MoiricRatchetCustodyObservation {
        incumbent_ns_per_tok: Some(20_000_000),
        candidate_ns_per_tok: Some(19_900_000), // exact 50 bps improvement
        incumbent_dual_rail_uj_per_task: Some(1_000_000),
        candidate_dual_rail_uj_per_task: Some(1_005_000), // exact +50 bps non-regression boundary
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

    // 1. Exact boundary admission on PublicInternet with 50 bps improvement on ns_per_tok.
    let ok_rep = MoiricRatchetAndRealmCustody::evaluate(&base_ok);
    assert!(ok_rep.admitted);
    assert_eq!(ok_rep.assessment, Assessment::Satisfied);
    assert_eq!(
        ok_rep.realm_exposure,
        Some(RealmExposureScope::PublicInternet)
    );
    assert!(ok_rep.ratchet_monotonic_improvement);
    assert!(ok_rep.ratchet_non_regressing);
    assert!(ok_rep.realm_custody_verified);
    assert_eq!(ok_rep.reject_reason, None);
    assert_eq!(RATCHET_DEADBAND_BPS, 50);

    // 2. Exact 50 bps improvement on dual_rail_uj_per_task alone (with negative NLL delta).
    let uj_improve = MoiricRatchetCustodyObservation {
        candidate_ns_per_tok: Some(19_900_001), // 49.9995 bps (neutral)
        candidate_dual_rail_uj_per_task: Some(995_000), // exact 50 bps improvement
        eval_nll_delta_micro_nats: Some(-250),
        ..base_ok
    };
    let uj_rep = MoiricRatchetAndRealmCustody::evaluate(&uj_improve);
    assert!(uj_rep.admitted);
    assert_eq!(uj_rep.assessment, Assessment::Satisfied);
    assert!(uj_rep.ratchet_monotonic_improvement);
    assert!(uj_rep.ratchet_non_regressing);

    // 3. Neutral non-regression inside 50 bps deadband on both axes -> admitted, monotonic_improvement = false.
    let neutral = MoiricRatchetCustodyObservation {
        candidate_ns_per_tok: Some(19_900_001),
        candidate_dual_rail_uj_per_task: Some(995_001),
        ..base_ok
    };
    let neutral_rep = MoiricRatchetAndRealmCustody::evaluate(&neutral);
    assert!(neutral_rep.admitted);
    assert_eq!(neutral_rep.assessment, Assessment::Satisfied);
    assert!(!neutral_rep.ratchet_monotonic_improvement);
    assert!(neutral_rep.ratchet_non_regressing);

    // 4. PrivateMesh scope admits without requiring public-internet custody telemetry.
    let private_ok = MoiricRatchetCustodyObservation {
        realm_exposure: Some(RealmExposureScope::PrivateMesh),
        private_vault_fds_open: None,
        public_db_readonly: None,
        mutation_routes_enabled: None,
        public_to_private_citations: None,
        ..base_ok
    };
    let priv_rep = MoiricRatchetAndRealmCustody::evaluate(&private_ok);
    assert!(priv_rep.admitted);
    assert_eq!(priv_rep.assessment, Assessment::Satisfied);
    assert_eq!(
        priv_rep.realm_exposure,
        Some(RealmExposureScope::PrivateMesh)
    );
    assert!(priv_rep.realm_custody_verified);

    // 5. PublicInternet custody breaches fail closed as Variance::Broken (catches SM-GOVERNOR-008).
    for (bad_obs, expected_reason) in [
        (
            MoiricRatchetCustodyObservation {
                private_vault_fds_open: Some(1),
                ..base_ok
            },
            MoiricRatchetRejectReason::PrivateVaultFdLeak,
        ),
        (
            MoiricRatchetCustodyObservation {
                public_db_readonly: Some(false),
                ..base_ok
            },
            MoiricRatchetRejectReason::PublicDbNotReadOnly,
        ),
        (
            MoiricRatchetCustodyObservation {
                mutation_routes_enabled: Some(true),
                ..base_ok
            },
            MoiricRatchetRejectReason::MutationRoutesEnabled,
        ),
        (
            MoiricRatchetCustodyObservation {
                public_to_private_citations: Some(1),
                ..base_ok
            },
            MoiricRatchetRejectReason::PublicToPrivateCitationLeak,
        ),
    ] {
        let rep = MoiricRatchetAndRealmCustody::evaluate(&bad_obs);
        assert!(!rep.admitted);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::Broken));
        assert!(!rep.ratchet_monotonic_improvement);
        assert!(!rep.ratchet_non_regressing);
        assert!(!rep.realm_custody_verified);
        assert_eq!(rep.reject_reason, Some(expected_reason));
    }

    // 6. Promotion ratchet & silicon guardrail breaches fail closed as Variance::Broken.
    for (bad_obs, expected_reason, exp_improve, exp_non_reg) in [
        (
            MoiricRatchetCustodyObservation {
                unpinned_power_verified: Some(false),
                ..base_ok
            },
            MoiricRatchetRejectReason::UnpinnedPowerUnverified,
            false,
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                incumbent_ns_per_tok: Some(0),
                ..base_ok
            },
            MoiricRatchetRejectReason::NonPositiveSiliconMetric,
            false,
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                candidate_ns_per_tok: Some(0),
                ..base_ok
            },
            MoiricRatchetRejectReason::NonPositiveSiliconMetric,
            false,
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                incumbent_dual_rail_uj_per_task: Some(0),
                ..base_ok
            },
            MoiricRatchetRejectReason::NonPositiveSiliconMetric,
            false,
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                candidate_dual_rail_uj_per_task: Some(0),
                ..base_ok
            },
            MoiricRatchetRejectReason::NonPositiveSiliconMetric,
            false,
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                eval_nll_delta_micro_nats: Some(RATCHET_MAX_EVAL_NLL_DELTA_MICRO_NATS + 1),
                ..base_ok
            },
            MoiricRatchetRejectReason::EvalNllRegressionExceeded,
            true,
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                vram_free_serving_mib: Some(RATCHET_MIN_VRAM_FREE_SERVING_MIB - 1),
                ..base_ok
            },
            MoiricRatchetRejectReason::InsufficientServingVramReserve,
            true,
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                vram_idle_parked_mib: Some(1),
                ..base_ok
            },
            MoiricRatchetRejectReason::IdleParkedVramNonZero,
            true,
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                candidate_ns_per_tok: Some(20_100_001), // 1 unit past +50 bps regression
                ..base_ok
            },
            MoiricRatchetRejectReason::SiliconMetricRegressed,
            false,
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                candidate_dual_rail_uj_per_task: Some(1_005_001), // 1 unit past +50 bps regression
                ..base_ok
            },
            MoiricRatchetRejectReason::SiliconMetricRegressed,
            true,
            false,
        ),
    ] {
        let rep = MoiricRatchetAndRealmCustody::evaluate(&bad_obs);
        assert!(!rep.admitted);
        assert_eq!(rep.assessment, Assessment::Variance(Variance::Broken));
        assert_eq!(rep.ratchet_monotonic_improvement, exp_improve);
        assert_eq!(rep.ratchet_non_regressing, exp_non_reg);
        assert!(rep.realm_custody_verified);
        assert_eq!(rep.reject_reason, Some(expected_reason));
    }

    // 7. Missing required telemetry returns Assessment::Indeterminate (N13), never Variance.
    for (missing, expected_custody_verified) in [
        (
            MoiricRatchetCustodyObservation {
                realm_exposure: None,
                ..base_ok
            },
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                private_vault_fds_open: None,
                ..base_ok
            },
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                public_db_readonly: None,
                ..base_ok
            },
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                mutation_routes_enabled: None,
                ..base_ok
            },
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                public_to_private_citations: None,
                ..base_ok
            },
            false,
        ),
        (
            MoiricRatchetCustodyObservation {
                incumbent_ns_per_tok: None,
                ..base_ok
            },
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                candidate_ns_per_tok: None,
                ..base_ok
            },
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                incumbent_dual_rail_uj_per_task: None,
                ..base_ok
            },
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                candidate_dual_rail_uj_per_task: None,
                ..base_ok
            },
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                eval_nll_delta_micro_nats: None,
                ..base_ok
            },
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                vram_free_serving_mib: None,
                ..base_ok
            },
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                vram_idle_parked_mib: None,
                ..base_ok
            },
            true,
        ),
        (
            MoiricRatchetCustodyObservation {
                unpinned_power_verified: None,
                ..base_ok
            },
            true,
        ),
    ] {
        let rep = MoiricRatchetAndRealmCustody::evaluate(&missing);
        assert!(!rep.admitted);
        assert!(!rep.ratchet_monotonic_improvement);
        assert!(!rep.ratchet_non_regressing);
        assert_eq!(rep.realm_custody_verified, expected_custody_verified);
        assert_eq!(
            rep.assessment,
            Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))
        );
        assert_eq!(
            rep.reject_reason,
            Some(MoiricRatchetRejectReason::MissingTelemetry)
        );
    }
}
