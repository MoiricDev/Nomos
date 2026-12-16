//! Black-box verifier oracle tests for `nomos_core::dataplane::halda` and
//! `nomos_core::governor::silicon` (ADR 0039, Slice 30).

use nomos_core::assessment::{Assessment, Reason, Variance};
use nomos_core::dataplane::{
    HALDA_MIB_BYTES, HALDA_PSI_BPS_SCALE, HaldaLayerSpec, HaldaLinkKind, HaldaNodeSpec,
    HaldaPlacementConfig, HaldaPlanError, MAX_HALDA_LAYERS, MAX_HALDA_NODES, SmuClockFrame,
    plan_halda_placement,
};
use nomos_core::governor::{
    CLOCK_FLOOR_RATCHET_STEP_MHZ, RYZEN_SMU_PM_TABLE_VERSION_CEZANNE, SiliconGovernor,
    SiliconGovernorConfig, SiliconHealthSignal, SiliconHealthStatus, SiliconPhase, SiliconSample,
    step_silicon_governor,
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
