//! Black-box domain oracle for whole-machine `g15-01` L3/UMC/L2/homeostasis lease admission.

use nomos_core::governor::edge_homeostasis::{
    G15_BATTERY_COAST_MIN_EXIT_Q16, G15_L2_ORGAN_RING_MAX_BYTES, G15_L3_WORKING_SET_MAX_BYTES,
    G15_MAX_DDR4_STREAMERS, G15_MAX_T0_VRAM_MIB, G15_THERMAL_DAMP_ENTER_Q16,
    WholeMachineLeaseObservation, WholeMachineLeaseRejectReason, evaluate_whole_machine_lease,
};

fn clean_obs() -> WholeMachineLeaseObservation {
    WholeMachineLeaseObservation {
        l3_working_set_bytes: G15_L3_WORKING_SET_MAX_BYTES,
        ddr4_streamer_count: G15_MAX_DDR4_STREAMERS,
        l2_organ_ring_bytes: G15_L2_ORGAN_RING_MAX_BYTES,
        t0_vram_mib: G15_MAX_T0_VRAM_MIB,
        battery_coast_exit_q16: G15_BATTERY_COAST_MIN_EXIT_Q16,
        ram_buffer_spindle: true,
        battery_coast_idle_nvme_write_bps: 0,
    }
}

#[test]
fn admits_exact_g15_envelope_and_zero_idle_nvme() {
    let report = evaluate_whole_machine_lease(&clean_obs());
    assert!(report.admitted);
    assert_eq!(report.reject_reason, None);
    const {
        assert!(G15_BATTERY_COAST_MIN_EXIT_Q16 > G15_THERMAL_DAMP_ENTER_Q16);
    }
}

#[test]
fn rejects_each_whole_machine_boundary_violation() {
    let cases = [
        (
            WholeMachineLeaseObservation {
                l3_working_set_bytes: G15_L3_WORKING_SET_MAX_BYTES + 1,
                ..clean_obs()
            },
            WholeMachineLeaseRejectReason::L3BudgetExceeded,
        ),
        (
            WholeMachineLeaseObservation {
                ddr4_streamer_count: 2,
                ..clean_obs()
            },
            WholeMachineLeaseRejectReason::UmcMultiStreamerContention,
        ),
        (
            WholeMachineLeaseObservation {
                l2_organ_ring_bytes: G15_L2_ORGAN_RING_MAX_BYTES + 1,
                ..clean_obs()
            },
            WholeMachineLeaseRejectReason::L2OrganRingExceeded,
        ),
        (
            WholeMachineLeaseObservation {
                t0_vram_mib: G15_MAX_T0_VRAM_MIB + 1,
                ..clean_obs()
            },
            WholeMachineLeaseRejectReason::VramBudgetExceeded,
        ),
        (
            WholeMachineLeaseObservation {
                battery_coast_exit_q16: G15_BATTERY_COAST_MIN_EXIT_Q16 - 1,
                ..clean_obs()
            },
            WholeMachineLeaseRejectReason::HysteresisDeadbandTooNarrow,
        ),
        (
            WholeMachineLeaseObservation {
                ram_buffer_spindle: true,
                battery_coast_idle_nvme_write_bps: 1,
                ..clean_obs()
            },
            WholeMachineLeaseRejectReason::BatteryIdleNvmeLeak,
        ),
    ];
    for (obs, expected) in cases {
        let report = evaluate_whole_machine_lease(&obs);
        assert!(!report.admitted);
        assert_eq!(report.reject_reason, Some(expected));
    }
    // Non-RAM-buffered mode (AC sustained) permits non-zero NVMe write rate.
    let ac_obs = WholeMachineLeaseObservation {
        ram_buffer_spindle: false,
        battery_coast_idle_nvme_write_bps: 4_096,
        ..clean_obs()
    };
    assert!(evaluate_whole_machine_lease(&ac_obs).admitted);
}
