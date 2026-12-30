//! Pure `#![no_std]` whole-machine `g15-01` L3/UMC/L2/homeostasis lease admission.
//!
//! Enforces Zen 3 `12 MiB` L3 working-set confinement, `MAX_DDR4_STREAMERS = 1`,
//! `3 x 512 KiB = 1.50 MiB` `GA107` GPU-L2 organ-ring residency, `<= 3,840 MiB` `T0`
//! VRAM budget, `BatteryCoast` hysteresis deadband (`>= 22_938 > 19_661`), and
//! `0 B/s` idle NVMe writes when `ram_buffer_spindle` is enabled.

/// Maximum L3-confined CPU worker working set inside Cezanne `16 MiB` L3 (`12 MiB`).
pub const G15_L3_WORKING_SET_MAX_BYTES: u64 = 12 * 1024 * 1024;
/// Maximum concurrent DDR4/NVMe/DMA streamers to avoid the `7.35x` UMC latency cliff.
pub const G15_MAX_DDR4_STREAMERS: u8 = 1;
/// Maximum GPU-L2 micro-organ ring bytes (`3 x 512 KiB = 1.50 MiB` inside `2.0 MiB` L2).
pub const G15_L2_ORGAN_RING_MAX_BYTES: u64 = 3 * 512 * 1024;
/// Hard ceiling on co-resident `T0` VRAM on `g15-01` (`4,096 - 256 = 3,840 MiB`).
pub const G15_MAX_T0_VRAM_MIB: u32 = 3_840;
/// `ThermalDamp` energy entry threshold in `Q16.16` (`0.30`).
pub const G15_THERMAL_DAMP_ENTER_Q16: u32 = 19_661;
/// Minimum `BatteryCoast` exit threshold in `Q16.16` (`0.35`, `5%` deadband above `19_661`).
pub const G15_BATTERY_COAST_MIN_EXIT_Q16: u32 = 22_938;

/// Input observation checked by [`evaluate_whole_machine_lease`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WholeMachineLeaseObservation {
    /// Total L3-resident CPU working set in bytes (`<= 12 MiB`).
    pub l3_working_set_bytes: u64,
    /// Number of concurrent DDR4/NVMe/DMA streamer threads (`<= 1`).
    pub ddr4_streamer_count: u8,
    /// Total GPU-L2 virtual organ ring allocation in bytes (`<= 1.50 MiB`).
    pub l2_organ_ring_bytes: u64,
    /// Co-resident `T0` VRAM allocation in MiB (`<= 3,840`).
    pub t0_vram_mib: u32,
    /// Configured `BatteryCoast` hysteresis exit threshold in `Q16.16` (`>= 22_938`).
    pub battery_coast_exit_q16: u32,
    /// True when the active posture buffers telemetry frames in RAM.
    pub ram_buffer_spindle: bool,
    /// Observed idle NVMe write rate in bytes/sec while `ram_buffer_spindle` is active.
    pub battery_coast_idle_nvme_write_bps: u64,
}

/// Fail-closed rejection reasons for whole-machine `g15-01` lease admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WholeMachineLeaseRejectReason {
    /// CPU L3 working set exceeds `12 MiB`.
    L3BudgetExceeded,
    /// More than one concurrent DDR4 streamer would trigger the UMC cliff.
    UmcMultiStreamerContention,
    /// GPU-L2 organ ring exceeds `3 x 512 KiB = 1.50 MiB`.
    L2OrganRingExceeded,
    /// `T0` VRAM allocation exceeds `3,840 MiB`.
    VramBudgetExceeded,
    /// `BatteryCoast` exit threshold lacks hysteresis deadband above `19_661`.
    HysteresisDeadbandTooNarrow,
    /// Idle NVMe writes occurred while `ram_buffer_spindle` was active.
    BatteryIdleNvmeLeak,
}

impl WholeMachineLeaseRejectReason {
    /// Stable snake-case label for CLI JSON output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::L3BudgetExceeded => "l3_budget_exceeded",
            Self::UmcMultiStreamerContention => "umc_multi_streamer_contention",
            Self::L2OrganRingExceeded => "l2_organ_ring_exceeded",
            Self::VramBudgetExceeded => "vram_budget_exceeded",
            Self::HysteresisDeadbandTooNarrow => "hysteresis_deadband_too_narrow",
            Self::BatteryIdleNvmeLeak => "battery_idle_nvme_leak",
        }
    }
}

/// Verdict emitted by [`evaluate_whole_machine_lease`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WholeMachineLeaseReport {
    /// True iff every whole-machine hardware boundary is satisfied.
    pub admitted: bool,
    /// First violated boundary when `admitted == false`.
    pub reject_reason: Option<WholeMachineLeaseRejectReason>,
}

/// Evaluates whether `obs` fits the whole-machine `g15-01` L3/UMC/L2/homeostasis envelope.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub const fn evaluate_whole_machine_lease(
    obs: &WholeMachineLeaseObservation,
) -> WholeMachineLeaseReport {
    let reason = if obs.l3_working_set_bytes > G15_L3_WORKING_SET_MAX_BYTES {
        Some(WholeMachineLeaseRejectReason::L3BudgetExceeded)
    } else if obs.ddr4_streamer_count > G15_MAX_DDR4_STREAMERS {
        Some(WholeMachineLeaseRejectReason::UmcMultiStreamerContention)
    } else if obs.l2_organ_ring_bytes > G15_L2_ORGAN_RING_MAX_BYTES {
        Some(WholeMachineLeaseRejectReason::L2OrganRingExceeded)
    } else if obs.t0_vram_mib > G15_MAX_T0_VRAM_MIB {
        Some(WholeMachineLeaseRejectReason::VramBudgetExceeded)
    } else if obs.battery_coast_exit_q16 < G15_BATTERY_COAST_MIN_EXIT_Q16 {
        Some(WholeMachineLeaseRejectReason::HysteresisDeadbandTooNarrow)
    } else if obs.ram_buffer_spindle && obs.battery_coast_idle_nvme_write_bps > 0 {
        Some(WholeMachineLeaseRejectReason::BatteryIdleNvmeLeak)
    } else {
        None
    };
    WholeMachineLeaseReport {
        admitted: reason.is_none(),
        reject_reason: reason,
    }
}
