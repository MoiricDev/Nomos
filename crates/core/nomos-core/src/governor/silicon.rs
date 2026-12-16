//! Pure `#![no_std]` phase-aware Silicon Governor FSM (`Prefill`, `DecodeKnee`,
//! `HybridMoE`) coupled to Cezanne `ryzen_smu_drv` `0x00400005` telemetry,
//! GPU DVFS clock-floor ratcheting (`+45 MHz`), and `Assessment::Variance`
//! hardware-health escalation (ADR 0039).

use crate::assessment::{Assessment, Reason, Variance};
use crate::dataplane::smu::SmuClockFrame;
use crate::observation::CollectionFailure;

/// Expected AMD Cezanne `ryzen_smu_drv` `pm_table` ABI version (`0x00400005`).
pub const RYZEN_SMU_PM_TABLE_VERSION_CEZANNE: u32 = 0x0040_0005;

/// Monotonic GPU SM clock-floor increment applied per silicon health fault (`+45 MHz`).
pub const CLOCK_FLOOR_RATCHET_STEP_MHZ: u32 = 45;

/// Inference execution phase driving GPU DVFS and Ryzen SMU STAPM / FCLK profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiliconPhase {
    /// Compute-bound prompt prefill: peak SM boost and peak MCLK.
    Prefill,
    /// Memory-bandwidth-bound autoregressive decode: peak MCLK with downclocked SM knee.
    DecodeKnee,
    /// Hybrid GPU T0 + Ryzen 8T T1 MoE co-execution: elevated STAPM and 1600 MHz 1:1:1 FCLK.
    HybridMoE,
}

/// Hardware-health probe outcome reported by ABFT, `%smid` canary, VRAM scrub, or CPU pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiliconHealthSignal {
    /// All active integrity probes passed.
    Healthy,
    /// Algorithm-Based Fault Tolerance linear checksum detected a silent numerical flip.
    AbftBitFlip,
    /// Per-SM PTX `%smid` micro-canary detected an ALU divergence.
    SmidCanaryFault,
    /// Non-ECC GDDR6 page scrub detected weight-page bit rot.
    NonEccPageBitRot,
    /// Mercurial or dead CPU worker core stalled a barrier probe.
    MercurialCoreStall,
}

/// Accumulated hardware-health state maintained by [`SiliconGovernor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiliconHealthStatus {
    /// No faults observed; base DVFS floor active.
    Healthy,
    /// One or more undervolt/ALU faults raised the SM clock floor monotonically.
    Ratcheted,
    /// Severe fault or sustained fault threshold crossed; operator intervention required.
    Quarantined,
}

/// Static silicon frequency, STAPM power, and quarantine thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiliconGovernorConfig {
    /// Initial GPU SM minimum clock floor in MHz.
    pub min_sm_clock_mhz: u32,
    /// Hard upper GPU SM clock ceiling in MHz.
    pub max_sm_clock_mhz: u32,
    /// Target GPU SM clock during [`SiliconPhase::Prefill`] in MHz.
    pub prefill_sm_clock_mhz: u32,
    /// Target GPU SM clock during [`SiliconPhase::DecodeKnee`] in MHz.
    pub decode_knee_sm_clock_mhz: u32,
    /// Target GPU SM clock during [`SiliconPhase::HybridMoE`] in MHz.
    pub hybrid_moe_sm_clock_mhz: u32,
    /// Peak GDDR6 memory clock (`MCLK`) target in MHz.
    pub peak_mclk_mhz: u32,
    /// Baseline Ryzen Infinity Fabric (`FCLK`) target in MHz.
    pub base_fclk_mhz: u32,
    /// Co-execution 1:1:1 Ryzen Infinity Fabric (`FCLK`) target for `HybridMoE` in MHz.
    pub hybrid_fclk_mhz: u32,
    /// Ryzen STAPM package power limit during `Prefill` in milliwatts.
    pub prefill_stapm_mw: u32,
    /// Ryzen STAPM package power limit during `DecodeKnee` in milliwatts.
    pub decode_knee_stapm_mw: u32,
    /// Ryzen STAPM package power limit during `HybridMoE` in milliwatts.
    pub hybrid_moe_stapm_mw: u32,
    /// Cumulative fault count that escalates [`SiliconHealthStatus::Ratcheted`] to `Quarantined`.
    pub quarantine_fault_threshold: u32,
}

impl Default for SiliconGovernorConfig {
    fn default() -> Self {
        Self {
            min_sm_clock_mhz: 900,
            max_sm_clock_mhz: 1695,
            prefill_sm_clock_mhz: 1500,
            decode_knee_sm_clock_mhz: 1050,
            hybrid_moe_sm_clock_mhz: 1140,
            peak_mclk_mhz: 6000,
            base_fclk_mhz: 1200,
            hybrid_fclk_mhz: 1600,
            prefill_stapm_mw: 35_000,
            decode_knee_stapm_mw: 25_000,
            hybrid_moe_stapm_mw: 45_000,
            quarantine_fault_threshold: 3,
        }
    }
}

/// One deterministic telemetry and health input to [`SiliconGovernor::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiliconSample {
    /// Requested execution phase for the next step.
    pub requested_phase: SiliconPhase,
    /// Reported `ryzen_smu_drv` `pm_table` version header (must equal `0x00400005`).
    pub smu_pm_table_version: u32,
    /// Decoded SMU clock frame from `nomos_core::dataplane::smu::decode_smu_pm_clocks`, if available.
    pub smu_clocks: Option<SmuClockFrame>,
    /// Observed GPU SM clock in MHz, if available.
    pub observed_sm_clock_mhz: Option<u32>,
    /// Hardware integrity probe signal for this step.
    pub health_signal: SiliconHealthSignal,
}

/// Actionable GPU DVFS and Ryzen SMU profile directive emitted per step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiliconProfileDirective {
    /// Active inference phase.
    pub phase: SiliconPhase,
    /// Target GPU SM clock in MHz (bounded below by `sm_clock_floor_mhz` and above by `max_sm_clock_mhz`).
    pub target_sm_clock_mhz: u32,
    /// Target GDDR6 memory clock in MHz.
    pub target_mclk_mhz: u32,
    /// Target Ryzen Infinity Fabric clock (`FCLK`) in MHz.
    pub target_fclk_mhz: u32,
    /// Target Ryzen STAPM power limit in milliwatts.
    pub target_stapm_mw: u32,
    /// Current monotonic GPU SM clock floor in MHz.
    pub sm_clock_floor_mhz: u32,
}

/// Complete output of one [`SiliconGovernor::step`] transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiliconGovernorDecision {
    /// Computed GPU DVFS and Ryzen SMU profile targets.
    pub directive: SiliconProfileDirective,
    /// Current accumulated hardware-health state.
    pub health_status: SiliconHealthStatus,
    /// Nomos [`Assessment`] surfacing `Satisfied`, `Variance`, or `Indeterminate` (N13).
    pub assessment: Assessment,
    /// Cumulative count of hardware-health faults observed.
    pub fault_count: u32,
    /// Count of `+45 MHz` clock-floor ratchet increments applied.
    pub ratchet_steps: u32,
}

/// Pure `#![no_std]` finite state machine governing phase-aware GPU/SMU profiles
/// and monotonic `+45 MHz` silicon-health clock-floor ratcheting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiliconGovernor {
    config: SiliconGovernorConfig,
    sm_clock_floor_mhz: u32,
    health_status: SiliconHealthStatus,
    fault_count: u32,
    ratchet_steps: u32,
}

impl SiliconGovernor {
    /// Initializes a healthy [`SiliconGovernor`] at `config.min_sm_clock_mhz`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    pub const fn new(config: SiliconGovernorConfig) -> Self {
        let floor = if config.min_sm_clock_mhz <= config.max_sm_clock_mhz {
            config.min_sm_clock_mhz
        } else {
            config.max_sm_clock_mhz
        };
        Self {
            config,
            sm_clock_floor_mhz: floor,
            health_status: SiliconHealthStatus::Healthy,
            fault_count: 0,
            ratchet_steps: 0,
        }
    }

    /// Current monotonic GPU SM clock floor in MHz.
    pub const fn sm_clock_floor_mhz(&self) -> u32 {
        self.sm_clock_floor_mhz
    }

    /// Current accumulated hardware-health state.
    pub const fn health_status(&self) -> SiliconHealthStatus {
        self.health_status
    }

    /// Cumulative number of silicon health faults observed.
    pub const fn fault_count(&self) -> u32 {
        self.fault_count
    }

    /// Number of `+45 MHz` clock-floor ratchets applied.
    pub const fn ratchet_steps(&self) -> u32 {
        self.ratchet_steps
    }

    /// Evaluates one [`SiliconSample`] deterministically with zero heap allocations.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    pub fn step(&mut self, sample: &SiliconSample) -> SiliconGovernorDecision {
        let (base_sm, target_fclk, target_stapm) = match sample.requested_phase {
            SiliconPhase::Prefill => (
                self.config.prefill_sm_clock_mhz,
                self.config.base_fclk_mhz,
                self.config.prefill_stapm_mw,
            ),
            SiliconPhase::DecodeKnee => (
                self.config.decode_knee_sm_clock_mhz,
                self.config.base_fclk_mhz,
                self.config.decode_knee_stapm_mw,
            ),
            SiliconPhase::HybridMoE => (
                self.config.hybrid_moe_sm_clock_mhz,
                self.config.hybrid_fclk_mhz,
                self.config.hybrid_moe_stapm_mw,
            ),
        };

        if sample.health_signal != SiliconHealthSignal::Healthy {
            self.fault_count = self.fault_count.saturating_add(1);
            let next_floor = self
                .sm_clock_floor_mhz
                .saturating_add(CLOCK_FLOOR_RATCHET_STEP_MHZ)
                .min(self.config.max_sm_clock_mhz);
            if next_floor > self.sm_clock_floor_mhz {
                self.sm_clock_floor_mhz = next_floor;
                self.ratchet_steps = self.ratchet_steps.saturating_add(1);
            }
            let severe = matches!(
                sample.health_signal,
                SiliconHealthSignal::NonEccPageBitRot | SiliconHealthSignal::MercurialCoreStall
            );
            if severe || self.fault_count >= self.config.quarantine_fault_threshold {
                self.health_status = SiliconHealthStatus::Quarantined;
            } else if self.health_status == SiliconHealthStatus::Healthy {
                self.health_status = SiliconHealthStatus::Ratcheted;
            }
            let directive =
                self.directive(sample.requested_phase, base_sm, target_fclk, target_stapm);
            return self.decision(directive, Assessment::Variance(Variance::Broken));
        }

        let directive = self.directive(sample.requested_phase, base_sm, target_fclk, target_stapm);
        if sample.smu_pm_table_version != RYZEN_SMU_PM_TABLE_VERSION_CEZANNE {
            return self.decision(
                directive,
                Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unsupported)),
            );
        }
        let (Some(smu), Some(observed_sm)) = (sample.smu_clocks, sample.observed_sm_clock_mhz)
        else {
            return self.decision(
                directive,
                Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable)),
            );
        };
        if self.health_status == SiliconHealthStatus::Quarantined {
            return self.decision(directive, Assessment::Variance(Variance::Broken));
        }
        if observed_sm < self.sm_clock_floor_mhz {
            return self.decision(directive, Assessment::Variance(Variance::ValueDiffers));
        }
        if sample.requested_phase == SiliconPhase::HybridMoE
            && smu.fclk_mhz < self.config.hybrid_fclk_mhz
        {
            return self.decision(directive, Assessment::Variance(Variance::ValueDiffers));
        }
        self.decision(directive, Assessment::Satisfied)
    }

    fn directive(
        &self,
        phase: SiliconPhase,
        base_sm: u32,
        target_fclk_mhz: u32,
        target_stapm_mw: u32,
    ) -> SiliconProfileDirective {
        let target_sm_clock_mhz = base_sm
            .max(self.sm_clock_floor_mhz)
            .min(self.config.max_sm_clock_mhz);
        SiliconProfileDirective {
            phase,
            target_sm_clock_mhz,
            target_mclk_mhz: self.config.peak_mclk_mhz,
            target_fclk_mhz,
            target_stapm_mw,
            sm_clock_floor_mhz: self.sm_clock_floor_mhz,
        }
    }

    const fn decision(
        &self,
        directive: SiliconProfileDirective,
        assessment: Assessment,
    ) -> SiliconGovernorDecision {
        SiliconGovernorDecision {
            directive,
            health_status: self.health_status,
            assessment,
            fault_count: self.fault_count,
            ratchet_steps: self.ratchet_steps,
        }
    }
}

/// Free-function wrapper advancing a [`SiliconGovernor`] by one [`SiliconSample`].
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn step_silicon_governor(
    state: &mut SiliconGovernor,
    sample: &SiliconSample,
) -> SiliconGovernorDecision {
    state.step(sample)
}

/// Required AMD Cezanne `amd-pstate-epp` value before inference/benchmark admission
/// (prevents Infinity Fabric sleep dropping PCIe H2D from `6.67 GB/s` to `4.45 GB/s`).
pub const AMD_PSTATE_EPP_PERFORMANCE: &str = "performance";

/// Nominal installed physical DIMM capacity (`8 GiB`) on a `g15-01` edge node.
pub const EXPECTED_PHYSICAL_RAM_8GIB_BYTES: u64 = 8 * 1_024 * 1_048_576;

/// GPU compute class evaluated by [`HardwareLockoutPreflight`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuComputeClass {
    /// Consumer GeForce Ampere (`sm_86`, e.g. RTX 3050 Ti) with 50% `FP16->FP32` accumulate throttle.
    GeForceAmpereSm86,
    /// Workstation or data-center GPU without consumer `FP16->FP32` throttling.
    UnthrottledOther,
}

/// Requested Tensor Core MMA precision mode evaluated by [`HardwareLockoutPreflight`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TensorPrecisionMode {
    /// `FP16 -> FP32` accumulate (50% throttled on GeForce Ampere `sm_86`).
    Fp16AccumFp32,
    /// `FP16 -> FP16` accumulate (`2x` unthrottled rate on `sm_86`).
    Fp16AccumFp16,
    /// `INT8 -> INT32` accumulate (`4x` unthrottled rate on `sm_86`).
    Int8AccumInt32,
}

/// Actionable Tensor Core precision recommendation emitted by [`HardwareLockoutPreflight`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecommendedTensorMode {
    /// Requested precision mode is unthrottled on the detected GPU class.
    KeepRequested,
    /// Switch from 50%-throttled `FP16->FP32` on GeForce `sm_86` to unthrottled `INT8->INT32` or `FP16->FP16`.
    Int8AccumInt32OrFp16AccumFp16,
}

/// Hardware observations evaluated by [`HardwareLockoutPreflight::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareLockoutObservation<'a> {
    /// GPU compute architecture class.
    pub gpu_class: GpuComputeClass,
    /// Requested Tensor Core precision mode.
    pub requested_precision: TensorPrecisionMode,
    /// Observed PCIe BAR1 aperture size in bytes, if available.
    pub bar1_aperture_bytes: Option<u64>,
    /// Observed total physical GPU VRAM size in bytes, if available.
    pub total_vram_bytes: Option<u64>,
    /// Physically installed DIMM RAM in bytes (for example `8 GiB` on `g15-01`).
    pub installed_physical_ram_bytes: u64,
    /// Usable post-BIOS OS RAM in bytes (for example `7.10 GiB` on `g15-01`), if available.
    pub usable_os_ram_bytes: Option<u64>,
    /// Maximum tolerated normal firmware/ACPI RAM reservation in bytes before flagging stolen BIOS UMA RAM.
    pub max_tolerated_bios_reserved_bytes: u64,
    /// Observed `/sys/devices/system/cpu/cpufreq/policy*/energy_performance_preference`, if available.
    pub amd_pstate_epp: Option<&'a str>,
}

/// Deterministic preflight report emitted by [`HardwareLockoutPreflight::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareLockoutReport {
    /// True only when all hardware lockout gates passed with complete telemetry.
    pub admitted_for_inference: bool,
    /// Nomos [`Assessment`]: `Satisfied` when admitted, `Variance(ValueDiffers)` on lockout failure,
    /// or `Indeterminate` on missing/malformed hardware observations (N13).
    pub assessment: Assessment,
    /// True when GeForce Ampere `sm_86` is configured with 50%-throttled `FP16->FP32`.
    pub sm86_fp16_fp32_throttled: bool,
    /// Recommended Tensor Core precision mode.
    pub recommended_precision: RecommendedTensorMode,
    /// True when `bar1_aperture_bytes == total_vram_bytes`.
    pub bar1_matches_vram: bool,
    /// True when `installed_physical_ram_bytes - usable_os_ram_bytes > max_tolerated_bios_reserved_bytes`.
    pub bios_uma_ram_stolen: bool,
    /// Bytes reserved/stolen between installed physical RAM and usable OS RAM.
    pub stolen_bios_ram_bytes: u64,
    /// True when `amd-pstate-epp` equals `"performance"`.
    pub amd_pstate_epp_performance: bool,
}

/// Pure `#![no_std]` hardware lockout preflight gate guarding edge inference admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HardwareLockoutPreflight;

impl HardwareLockoutPreflight {
    /// Evaluates GeForce `sm_86` `FP16->FP32` throttling, `BAR1 == total_vram`,
    /// stolen BIOS UMA RAM (`7.10 GiB < 8 GiB`), and `amd-pstate-epp == "performance"`.
    ///
    /// Complexity: $O(L)$ time where $L = \lvert \text{amd\_pstate\_epp} \rvert$, $O(1)$ auxiliary space.
    pub fn evaluate(obs: &HardwareLockoutObservation<'_>) -> HardwareLockoutReport {
        let sm86_fp16_fp32_throttled = obs.gpu_class == GpuComputeClass::GeForceAmpereSm86
            && obs.requested_precision == TensorPrecisionMode::Fp16AccumFp32;
        let recommended_precision = if sm86_fp16_fp32_throttled {
            RecommendedTensorMode::Int8AccumInt32OrFp16AccumFp16
        } else {
            RecommendedTensorMode::KeepRequested
        };

        let (Some(bar1), Some(vram), Some(usable_ram), Some(epp_raw)) = (
            obs.bar1_aperture_bytes.filter(|&b| b > 0),
            obs.total_vram_bytes.filter(|&v| v > 0),
            obs.usable_os_ram_bytes.filter(|&r| r > 0),
            obs.amd_pstate_epp.map(str::trim).filter(|s| !s.is_empty()),
        ) else {
            return HardwareLockoutReport {
                admitted_for_inference: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unavailable,
                )),
                sm86_fp16_fp32_throttled,
                recommended_precision,
                bar1_matches_vram: false,
                bios_uma_ram_stolen: false,
                stolen_bios_ram_bytes: 0,
                amd_pstate_epp_performance: false,
            };
        };

        let bar1_matches_vram = bar1 == vram;
        let amd_pstate_epp_performance = epp_raw == AMD_PSTATE_EPP_PERFORMANCE;

        if obs.installed_physical_ram_bytes == 0 || usable_ram > obs.installed_physical_ram_bytes {
            return HardwareLockoutReport {
                admitted_for_inference: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unsupported,
                )),
                sm86_fp16_fp32_throttled,
                recommended_precision,
                bar1_matches_vram,
                bios_uma_ram_stolen: false,
                stolen_bios_ram_bytes: 0,
                amd_pstate_epp_performance,
            };
        }

        let stolen_bios_ram_bytes = obs.installed_physical_ram_bytes - usable_ram;
        let bios_uma_ram_stolen = stolen_bios_ram_bytes > obs.max_tolerated_bios_reserved_bytes;

        let admitted_for_inference =
            !sm86_fp16_fp32_throttled && bar1_matches_vram && amd_pstate_epp_performance;
        let assessment = if admitted_for_inference {
            Assessment::Satisfied
        } else {
            Assessment::Variance(Variance::ValueDiffers)
        };

        HardwareLockoutReport {
            admitted_for_inference,
            assessment,
            sm86_fp16_fp32_throttled,
            recommended_precision,
            bar1_matches_vram,
            bios_uma_ram_stolen,
            stolen_bios_ram_bytes,
            amd_pstate_epp_performance,
        }
    }
}
