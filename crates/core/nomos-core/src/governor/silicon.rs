//! Pure `#![no_std]` phase-aware Silicon Governor FSM (`Prefill`, `DecodeKnee`,
//! `HybridMoE`) coupled to Cezanne `ryzen_smu_drv` `0x00400005` telemetry,
//! GPU DVFS clock-floor ratcheting (`+45 MHz`), and `Assessment::Variance`
//! hardware-health escalation (ADR 0039).

use core::net::IpAddr;

use crate::assessment::{Assessment, MetadataField, Reason, Variance};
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

/// Streaming Multiprocessor count on `g15-01` GeForce Ampere (`sm_86`, RTX 3050 Ti Mobile).
pub const SM86_SM_COUNT: u32 = 20;

/// Hardware ceiling of resident thread blocks per SM on GeForce Ampere (`sm_86`).
pub const SM86_MAX_ACTIVE_BLOCKS_PER_SM: u32 = 16;

/// Maximum concurrent persistent blocks on `sm_86` (`16 * 20 = 320`).
pub const SM86_MAX_PERSISTENT_BLOCKS: u32 = SM86_SM_COUNT * SM86_MAX_ACTIVE_BLOCKS_PER_SM;

/// Host-to-device synchronization mode for persistent `SDD` megakernels (ADR 0041).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MegakernelDoorbellMode {
    /// Host rings an asynchronous device doorbell; GPU never spin-polls host memory over PCIe.
    AsymmetricDoorbellOnly,
    /// GPU thread blocks spin-poll pinned host memory over PCIe (forbidden: starves H2D transfers).
    PcieGpuSpinPoll,
}

/// Persistent `SDD` megakernel launch configuration evaluated by [`MegakernelOccupancyGuard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MegakernelLaunchSpec {
    /// GPU compute architecture class.
    pub gpu_class: GpuComputeClass,
    /// Streaming Multiprocessor count on the target GPU (`20` on `sm_86`).
    pub sm_count: u32,
    /// Maximum resident thread blocks per SM (`16` hardware ceiling on `sm_86`).
    pub max_active_blocks_per_sm: u32,
    /// Requested persistent grid block count (`requested_blocks`).
    pub requested_blocks: u32,
    /// Synchronization doorbell mode (`AsymmetricDoorbellOnly` required).
    pub doorbell_mode: MegakernelDoorbellMode,
}

/// Deterministic rejection reason emitted by [`MegakernelOccupancyGuard::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MegakernelRejectReason {
    /// Launch geometry declared zero SMs, zero blocks/SM, zero requested blocks, or overflowed `u32`.
    InvalidLaunchGeometry,
    /// `sm_86` configuration claimed `max_active_blocks_per_sm > 16`.
    Sm86HardwareOccupancyCapExceeded,
    /// `requested_blocks > max_active_blocks_per_sm * sm_count` (persistent CTA deadlock risk).
    OccupancyDeadlockRisk,
    /// GPU spin-polling over PCIe requested instead of `AsymmetricDoorbellOnly`.
    PcieSpinPollForbidden,
}

/// Deterministic evaluation report emitted by [`MegakernelOccupancyGuard::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MegakernelGuardReport {
    /// True only when launch geometry, occupancy bound, and doorbell mode all pass.
    pub admitted: bool,
    /// Nomos [`Assessment`]: `Satisfied`, `Variance`, or `Indeterminate` (N13).
    pub assessment: Assessment,
    /// Maximum concurrent resident blocks (`max_active_blocks_per_sm * sm_count`).
    pub max_concurrent_blocks: u32,
    /// Remaining concurrent block headroom (`max_concurrent_blocks.saturating_sub(requested_blocks)`).
    pub occupancy_headroom_blocks: u32,
    /// True when `requested_blocks <= max_concurrent_blocks` and architecture occupancy cap holds.
    pub occupancy_safe: bool,
    /// True when `doorbell_mode == MegakernelDoorbellMode::AsymmetricDoorbellOnly`.
    pub doorbell_safe: bool,
    /// First deterministic rejection reason when `admitted == false`.
    pub reject_reason: Option<MegakernelRejectReason>,
}

/// Pure `#![no_std]` persistent megakernel occupancy deadlock and doorbell guard (ADR 0041).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MegakernelOccupancyGuard;

impl MegakernelOccupancyGuard {
    /// Rejects any persistent `SDD` launch where `requested_blocks > max_active_blocks_per_sm * sm_count`,
    /// where `sm_86` claims `> 16` blocks/SM, or where PCIe GPU spin-polling is requested.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary stack space (zero heap allocations).
    #[must_use]
    pub fn evaluate(spec: &MegakernelLaunchSpec) -> MegakernelGuardReport {
        let doorbell_safe = spec.doorbell_mode == MegakernelDoorbellMode::AsymmetricDoorbellOnly;
        if spec.sm_count == 0 || spec.max_active_blocks_per_sm == 0 || spec.requested_blocks == 0 {
            return MegakernelGuardReport {
                admitted: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unsupported,
                )),
                max_concurrent_blocks: 0,
                occupancy_headroom_blocks: 0,
                occupancy_safe: false,
                doorbell_safe,
                reject_reason: Some(MegakernelRejectReason::InvalidLaunchGeometry),
            };
        }
        let Some(max_concurrent_blocks) = spec.sm_count.checked_mul(spec.max_active_blocks_per_sm)
        else {
            return MegakernelGuardReport {
                admitted: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unsupported,
                )),
                max_concurrent_blocks: 0,
                occupancy_headroom_blocks: 0,
                occupancy_safe: false,
                doorbell_safe,
                reject_reason: Some(MegakernelRejectReason::InvalidLaunchGeometry),
            };
        };

        if spec.gpu_class == GpuComputeClass::GeForceAmpereSm86
            && spec.max_active_blocks_per_sm > SM86_MAX_ACTIVE_BLOCKS_PER_SM
        {
            return MegakernelGuardReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::ValueDiffers),
                max_concurrent_blocks,
                occupancy_headroom_blocks: 0,
                occupancy_safe: false,
                doorbell_safe,
                reject_reason: Some(MegakernelRejectReason::Sm86HardwareOccupancyCapExceeded),
            };
        }

        let occupancy_safe = spec.requested_blocks <= max_concurrent_blocks;
        let occupancy_headroom_blocks = max_concurrent_blocks.saturating_sub(spec.requested_blocks);
        if !occupancy_safe {
            return MegakernelGuardReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::Broken),
                max_concurrent_blocks,
                occupancy_headroom_blocks,
                occupancy_safe,
                doorbell_safe,
                reject_reason: Some(MegakernelRejectReason::OccupancyDeadlockRisk),
            };
        }
        if !doorbell_safe {
            return MegakernelGuardReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::ValueDiffers),
                max_concurrent_blocks,
                occupancy_headroom_blocks,
                occupancy_safe,
                doorbell_safe,
                reject_reason: Some(MegakernelRejectReason::PcieSpinPollForbidden),
            };
        }

        MegakernelGuardReport {
            admitted: true,
            assessment: Assessment::Satisfied,
            max_concurrent_blocks,
            occupancy_headroom_blocks,
            occupancy_safe,
            doorbell_safe,
            reject_reason: None,
        }
    }
}

/// Verified `g15-01` steady decode GPU SM efficiency sweet spot (`1350 MHz`).
pub const G15_STEADY_DECODE_SM_CLOCK_MHZ: u32 = 1_350;

/// Verified `g15-01` prefill burst GPU SM clock ceiling (`1695 MHz`).
pub const G15_PREFILL_BURST_SM_CLOCK_MHZ: u32 = 1_695;

/// Verified `g15-01` 1:1:1 Ryzen Infinity Fabric (`FCLK`) lock frequency (`1600 MHz`).
pub const G15_FABRIC_LOCK_FCLK_MHZ: u32 = 1_600;

/// Minimum Linux real-time `SCHED_FIFO` static priority (`1`).
pub const SCHED_FIFO_MIN_PRIORITY: u8 = 1;

/// Maximum Linux real-time `SCHED_FIFO` static priority (`99`).
pub const SCHED_FIFO_MAX_PRIORITY: u8 = 99;

/// Default minimum admitted `SCHED_FIFO` priority for `io_uring`/doorbell pollers (`50`).
pub const DEFAULT_POLLER_FIFO_MIN_PRIORITY: u8 = 50;

/// Default maximum admitted `SCHED_FIFO` priority for `io_uring`/doorbell pollers (`90`).
pub const DEFAULT_POLLER_FIFO_MAX_PRIORITY: u8 = 90;

/// Linux scheduling policy observed for `io_uring` and asymmetric doorbell pollers (ADR 0041).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollerSchedulingPolicy {
    /// Time-sharing `SCHED_OTHER` (rejected for deterministic `io_uring`/doorbell pollers).
    SchedOther,
    /// Real-time `SCHED_FIFO` with static priority (`1..=99`).
    SchedFifo {
        /// Static `SCHED_FIFO` priority (`1..=99`).
        priority: u8,
    },
}

/// Static policy envelope for [`EdgeSiliconGovernor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeSiliconGovernorConfig {
    /// Underlying GPU DVFS / SMU clock-floor ratchet configuration (`1350 MHz` decode / `1695 MHz` prefill).
    pub silicon: SiliconGovernorConfig,
    /// Required minimum Ryzen Infinity Fabric (`FCLK`) frequency in MHz (`1600 MHz`).
    pub required_fclk_mhz: u32,
    /// Minimum admitted `SCHED_FIFO` priority for `io_uring`/doorbell pollers (`>= 1`).
    pub min_poller_fifo_priority: u8,
    /// Maximum admitted `SCHED_FIFO` priority for `io_uring`/doorbell pollers (`<= 99`).
    pub max_poller_fifo_priority: u8,
}

impl EdgeSiliconGovernorConfig {
    /// Post-Von-Neumann `g15-01` profile (`1350 MHz` steady decode, `1695 MHz` prefill burst,
    /// `1600 MHz` `FCLK`, `SCHED_FIFO` `50..=90`).
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub const fn g15_post_von_neumann() -> Self {
        Self {
            silicon: SiliconGovernorConfig {
                min_sm_clock_mhz: G15_STEADY_DECODE_SM_CLOCK_MHZ,
                max_sm_clock_mhz: G15_PREFILL_BURST_SM_CLOCK_MHZ,
                prefill_sm_clock_mhz: G15_PREFILL_BURST_SM_CLOCK_MHZ,
                decode_knee_sm_clock_mhz: G15_STEADY_DECODE_SM_CLOCK_MHZ,
                hybrid_moe_sm_clock_mhz: G15_STEADY_DECODE_SM_CLOCK_MHZ,
                peak_mclk_mhz: 6_000,
                base_fclk_mhz: G15_FABRIC_LOCK_FCLK_MHZ,
                hybrid_fclk_mhz: G15_FABRIC_LOCK_FCLK_MHZ,
                prefill_stapm_mw: 35_000,
                decode_knee_stapm_mw: 25_000,
                hybrid_moe_stapm_mw: 45_000,
                quarantine_fault_threshold: 3,
            },
            required_fclk_mhz: G15_FABRIC_LOCK_FCLK_MHZ,
            min_poller_fifo_priority: DEFAULT_POLLER_FIFO_MIN_PRIORITY,
            max_poller_fifo_priority: DEFAULT_POLLER_FIFO_MAX_PRIORITY,
        }
    }
}

impl Default for EdgeSiliconGovernorConfig {
    fn default() -> Self {
        Self::g15_post_von_neumann()
    }
}

/// One deterministic telemetry sample evaluated by [`EdgeSiliconGovernor::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeSiliconSample<'a> {
    /// Underlying GPU phase, SMU clock frame, observed SM clock, and hardware-health signal.
    pub silicon: SiliconSample,
    /// Observed `/sys/devices/system/cpu/cpufreq/policy*/energy_performance_preference`, if available.
    pub amd_pstate_epp: Option<&'a str>,
    /// Observed scheduler policy for the `io_uring`/doorbell poller thread, if available.
    pub poller_scheduling: Option<PollerSchedulingPolicy>,
}

/// Complete deterministic decision emitted by [`EdgeSiliconGovernor::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeSiliconDecision {
    /// Underlying [`SiliconGovernorDecision`] carrying phase targets and monotonic `+45 MHz` ratchet state.
    pub silicon_decision: SiliconGovernorDecision,
    /// True only when clock floor, `amd-pstate-epp=performance`, `FCLK`, and `SCHED_FIFO` poller gates all pass.
    pub admitted: bool,
    /// Nomos [`Assessment`]: `Satisfied`, `Variance`, or `Indeterminate` (N13).
    pub assessment: Assessment,
    /// True when `amd-pstate-epp` equals `"performance"`.
    pub amd_pstate_epp_performance: bool,
    /// True when observed SMU `fclk_mhz >= required_fclk_mhz`.
    pub fclk_locked: bool,
    /// True when poller runs `SCHED_FIFO` inside `[min_poller_fifo_priority, max_poller_fifo_priority]`.
    pub poller_sched_fifo_admitted: bool,
}

/// Pure `#![no_std]` dynamic decode/prefill clock, fabric lock, and `SCHED_FIFO` poller governor (ADR 0041).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeSiliconGovernor {
    inner: SiliconGovernor,
    config: EdgeSiliconGovernorConfig,
}

impl EdgeSiliconGovernor {
    /// Initializes an [`EdgeSiliconGovernor`] composing [`SiliconGovernor`] without redefinition.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub const fn new(config: EdgeSiliconGovernorConfig) -> Self {
        Self {
            inner: SiliconGovernor::new(config.silicon),
            config,
        }
    }

    /// Current monotonic GPU SM clock floor in MHz.
    #[must_use]
    pub const fn sm_clock_floor_mhz(&self) -> u32 {
        self.inner.sm_clock_floor_mhz()
    }

    /// Current accumulated hardware-health state.
    #[must_use]
    pub const fn health_status(&self) -> SiliconHealthStatus {
        self.inner.health_status()
    }

    /// Evaluates one [`EdgeSiliconSample`] enforcing `1350 MHz` decode / `1695 MHz` prefill burst
    /// ratcheting, `amd-pstate-epp=performance` (`1600 MHz` `FCLK`), and `SCHED_FIFO` poller priority.
    ///
    /// Complexity: $O(\lvert e \rvert)$ time where $\lvert e \rvert$ is the `amd-pstate-epp` string length,
    /// $O(1)$ auxiliary stack space (zero heap allocations).
    pub fn step(&mut self, sample: &EdgeSiliconSample<'_>) -> EdgeSiliconDecision {
        let silicon_decision = self.inner.step(&sample.silicon);

        let epp_trimmed = sample
            .amd_pstate_epp
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let amd_pstate_epp_performance = epp_trimmed == Some(AMD_PSTATE_EPP_PERFORMANCE);
        let fclk_locked = sample
            .silicon
            .smu_clocks
            .is_some_and(|smu| smu.fclk_mhz >= self.config.required_fclk_mhz);
        let poller_sched_fifo_admitted = matches!(
            sample.poller_scheduling,
            Some(PollerSchedulingPolicy::SchedFifo { priority })
                if priority >= self.config.min_poller_fifo_priority
                    && priority <= self.config.max_poller_fifo_priority
        );

        if sample.silicon.health_signal != SiliconHealthSignal::Healthy
            || silicon_decision.health_status == SiliconHealthStatus::Quarantined
        {
            return EdgeSiliconDecision {
                silicon_decision,
                admitted: false,
                assessment: Assessment::Variance(Variance::Broken),
                amd_pstate_epp_performance,
                fclk_locked,
                poller_sched_fifo_admitted,
            };
        }

        if matches!(silicon_decision.assessment, Assessment::Indeterminate(_)) {
            return EdgeSiliconDecision {
                silicon_decision,
                admitted: false,
                assessment: silicon_decision.assessment,
                amd_pstate_epp_performance,
                fclk_locked,
                poller_sched_fifo_admitted,
            };
        }

        if epp_trimmed.is_none() || sample.poller_scheduling.is_none() {
            return EdgeSiliconDecision {
                silicon_decision,
                admitted: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unavailable,
                )),
                amd_pstate_epp_performance,
                fclk_locked,
                poller_sched_fifo_admitted,
            };
        }

        if self.config.min_poller_fifo_priority < SCHED_FIFO_MIN_PRIORITY
            || self.config.max_poller_fifo_priority > SCHED_FIFO_MAX_PRIORITY
            || self.config.min_poller_fifo_priority > self.config.max_poller_fifo_priority
        {
            return EdgeSiliconDecision {
                silicon_decision,
                admitted: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unsupported,
                )),
                amd_pstate_epp_performance,
                fclk_locked,
                poller_sched_fifo_admitted: false,
            };
        }

        let admitted = silicon_decision.assessment == Assessment::Satisfied
            && amd_pstate_epp_performance
            && fclk_locked
            && poller_sched_fifo_admitted;
        let assessment = if admitted {
            Assessment::Satisfied
        } else {
            Assessment::Variance(Variance::ValueDiffers)
        };

        EdgeSiliconDecision {
            silicon_decision,
            admitted,
            assessment,
            amd_pstate_epp_performance,
            fclk_locked,
            poller_sched_fifo_admitted,
        }
    }
}

/// Free-function wrapper advancing an [`EdgeSiliconGovernor`] by one [`EdgeSiliconSample`].
///
/// Complexity: $O(\lvert e \rvert)$ time where $\lvert e \rvert$ is the `amd-pstate-epp` string length,
/// $O(1)$ auxiliary stack space.
pub fn step_edge_silicon_governor(
    state: &mut EdgeSiliconGovernor,
    sample: &EdgeSiliconSample<'_>,
) -> EdgeSiliconDecision {
    state.step(sample)
}

/// Maximum allowed bushy-tree depth for `COWS` `FP32` `TreeWY` speculation (`4`) (ADR 0042).
pub const MAX_COWS_TREE_DEPTH: u8 = 4;

/// Host CPU microarchitecture class for non-temporal load-stream selection (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostCpuMicroarch {
    /// AMD Zen 3 (`znver3`), which requires `VMOVNTDQA` to bypass L3 victim promotion.
    AmdZen3,
    /// Intel Core microarchitecture, which uses `PREFETCHNTA` for non-temporal streaming.
    IntelCore,
}

/// Non-temporal streaming load instruction selected for `LSF` cache-bypass transfers (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NonTemporalStreamOp {
    /// Streaming load double-quadword (`VMOVNTDQA`), required on AMD Zen 3.
    Vmovntdqa,
    /// Non-temporal cache prefetch (`PREFETCHNTA`), valid on Intel Core and rejected on AMD Zen 3.
    PrefetchNta,
    /// Standard temporal write-back load without non-temporal cache bypass.
    TemporalDefault,
}

/// Tree-speculation accumulation kernel selected for `COWS` verification (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CowsTreeKernel {
    /// `FP32` bushy-tree `WY` kernel (`Fp32BushyTreeWy`), required with depth `1..=4`.
    Fp32BushyTreeWy,
    /// Sequential chain fallback lacking bushy-tree depth guarantees.
    SequentialFallback,
}

/// Telemetry observation evaluated by [`ManyBodyInterferenceGuard::evaluate`] (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManyBodyInterferenceObservation {
    /// Populated physical DRAM memory channels (`1` single-channel, `>= 2` multi-channel), if observed.
    pub dram_channels: Option<u8>,
    /// Host CPU microarchitecture class, if observed.
    pub cpu_microarch: Option<HostCpuMicroarch>,
    /// Active non-temporal streaming instruction (`LSF`), if observed.
    pub lsf_stream_op: Option<NonTemporalStreamOp>,
    /// Whether `LSF` non-temporal cache-bypass streaming is enabled.
    pub lsf_enabled: bool,
    /// Whether `RCL` resident cache locking is enabled.
    pub rcl_enabled: bool,
    /// Whether `COWS` speculative tree accumulation is enabled.
    pub cows_enabled: bool,
    /// Active `COWS` tree-speculation kernel, if observed.
    pub cows_kernel: Option<CowsTreeKernel>,
    /// Maximum speculative tree depth for `COWS` (`1..=4`), if observed.
    pub cows_max_tree_depth: Option<u8>,
    /// Whether `LAR` lookahead asynchronous expert routing is enabled.
    pub lar_enabled: bool,
}

/// Deterministic rejection reason emitted by [`ManyBodyInterferenceGuard::evaluate`] (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManyBodyRejectReason {
    /// Required DRAM channel, CPU microarchitecture, `LSF`, or `COWS` telemetry was missing (`None`) or zero.
    MissingOrInvalidTelemetry,
    /// `LSF` enabled with an incompatible non-temporal stream op (for example `AmdZen3 + PrefetchNta`).
    IncompatibleLsfStreamOp,
    /// `COWS` enabled with non-`Fp32BushyTreeWy` kernel or `max_tree_depth` outside `1..=4`.
    InvalidCowsTreeConfig,
    /// Single-channel DRAM (`dram_channels == 1`) activated `LAR + RCL` without both valid `LSF` and valid `COWS`.
    SingleChannelManyBodyCollapse,
}

/// Deterministic evaluation report emitted by [`ManyBodyInterferenceGuard::evaluate`] (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManyBodyInterferenceReport {
    /// True only when telemetry is complete and all many-body interference invariants hold.
    pub admitted: bool,
    /// Nomos [`Assessment`]: `Satisfied`, `Variance`, or `Indeterminate` (N13).
    pub assessment: Assessment,
    /// True when `lsf_enabled` and `(cpu_microarch, lsf_stream_op)` is a valid pairing.
    pub lsf_valid: bool,
    /// True when `cows_enabled`, `cows_kernel == Some(Fp32BushyTreeWy)`, and depth is in `1..=4`.
    pub cows_valid: bool,
    /// True when `dram_channels == 1` and both `lar_enabled` and `rcl_enabled` are active.
    pub single_channel_lar_rcl_active: bool,
    /// First deterministic rejection reason when `admitted == false`.
    pub reject_reason: Option<ManyBodyRejectReason>,
}

/// Pure `#![no_std]` many-body silicon interference guard for single-channel DRAM co-execution (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ManyBodyInterferenceGuard;

impl ManyBodyInterferenceGuard {
    /// Evaluates single-channel DRAM `LAR + RCL` collapse safety, microarchitecture-valid `LSF`
    /// (`AmdZen3 + Vmovntdqa` or `IntelCore + PrefetchNta`), and `COWS` (`Fp32BushyTreeWy`,
    /// depth `1..=4`). Missing telemetry returns `Assessment::Indeterminate` (N13).
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary stack space (zero heap allocations).
    #[must_use]
    pub fn evaluate(obs: &ManyBodyInterferenceObservation) -> ManyBodyInterferenceReport {
        let (Some(dram_channels), Some(cpu_microarch)) = (obs.dram_channels, obs.cpu_microarch)
        else {
            return ManyBodyInterferenceReport {
                admitted: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unavailable,
                )),
                lsf_valid: false,
                cows_valid: false,
                single_channel_lar_rcl_active: false,
                reject_reason: Some(ManyBodyRejectReason::MissingOrInvalidTelemetry),
            };
        };

        if dram_channels == 0 {
            return ManyBodyInterferenceReport {
                admitted: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unsupported,
                )),
                lsf_valid: false,
                cows_valid: false,
                single_channel_lar_rcl_active: false,
                reject_reason: Some(ManyBodyRejectReason::MissingOrInvalidTelemetry),
            };
        }

        let single_channel_lar_rcl_active =
            dram_channels == 1 && obs.lar_enabled && obs.rcl_enabled;

        if obs.lsf_enabled && obs.lsf_stream_op.is_none() {
            return ManyBodyInterferenceReport {
                admitted: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unavailable,
                )),
                lsf_valid: false,
                cows_valid: false,
                single_channel_lar_rcl_active,
                reject_reason: Some(ManyBodyRejectReason::MissingOrInvalidTelemetry),
            };
        }

        if obs.cows_enabled && (obs.cows_kernel.is_none() || obs.cows_max_tree_depth.is_none()) {
            return ManyBodyInterferenceReport {
                admitted: false,
                assessment: Assessment::Indeterminate(Reason::CollectionFailed(
                    CollectionFailure::Unavailable,
                )),
                lsf_valid: false,
                cows_valid: false,
                single_channel_lar_rcl_active,
                reject_reason: Some(ManyBodyRejectReason::MissingOrInvalidTelemetry),
            };
        }

        let lsf_op_matches_arch = matches!(
            (cpu_microarch, obs.lsf_stream_op),
            (
                HostCpuMicroarch::AmdZen3,
                Some(NonTemporalStreamOp::Vmovntdqa)
            ) | (
                HostCpuMicroarch::IntelCore,
                Some(NonTemporalStreamOp::PrefetchNta)
            )
        );
        let lsf_valid = obs.lsf_enabled && lsf_op_matches_arch;

        let cows_config_valid = obs.cows_kernel == Some(CowsTreeKernel::Fp32BushyTreeWy)
            && obs
                .cows_max_tree_depth
                .is_some_and(|depth| (1..=MAX_COWS_TREE_DEPTH).contains(&depth));
        let cows_valid = obs.cows_enabled && cows_config_valid;

        if obs.lsf_enabled && !lsf_op_matches_arch {
            return ManyBodyInterferenceReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::ValueDiffers),
                lsf_valid,
                cows_valid,
                single_channel_lar_rcl_active,
                reject_reason: Some(ManyBodyRejectReason::IncompatibleLsfStreamOp),
            };
        }

        if obs.cows_enabled && !cows_config_valid {
            return ManyBodyInterferenceReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::ValueDiffers),
                lsf_valid,
                cows_valid,
                single_channel_lar_rcl_active,
                reject_reason: Some(ManyBodyRejectReason::InvalidCowsTreeConfig),
            };
        }

        if single_channel_lar_rcl_active && !(lsf_valid && cows_valid) {
            return ManyBodyInterferenceReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::Broken),
                lsf_valid,
                cows_valid,
                single_channel_lar_rcl_active,
                reject_reason: Some(ManyBodyRejectReason::SingleChannelManyBodyCollapse),
            };
        }

        ManyBodyInterferenceReport {
            admitted: true,
            assessment: Assessment::Satisfied,
            lsf_valid,
            cows_valid,
            single_channel_lar_rcl_active,
            reject_reason: None,
        }
    }
}

/// Strict owner-read-only POSIX mode (`0o400`) accepted for private-mesh bearer credentials (ADR 0043).
pub const MESH_CREDENTIAL_MODE_READ_ONLY: u16 = 0o400;

/// Strict owner-read-write POSIX mode (`0o600`) accepted for private-mesh bearer credentials (ADR 0043).
pub const MESH_CREDENTIAL_MODE_READ_WRITE: u16 = 0o600;

/// Minimum bearer-token cryptographic entropy in bytes (`32`) required on private encrypted mesh (ADR 0043).
pub const MESH_MIN_TOKEN_ENTROPY_BYTES: u32 = 32;

/// Minimum allowed idle model-unload timeout in seconds (`30`) (ADR 0043).
pub const MESH_IDLE_UNLOAD_MIN_SECS: u32 = 30;

/// Maximum allowed idle model-unload timeout in seconds (`3600`) (ADR 0043).
pub const MESH_IDLE_UNLOAD_MAX_SECS: u32 = 3_600;

/// Minimum required free GPU VRAM headroom in MiB (`256`) for active serving admission (ADR 0043).
pub const MESH_MIN_VRAM_FREE_MIB: u32 = 256;

/// Network exposure classification of an IPv4 or IPv6 serving bind address (ADR 0043).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindAddressClass {
    /// Loopback-only listener (`127.0.0.0/8` or `::1`).
    Loopback,
    /// Private encrypted mesh listener (`100.64.0.0/10`, `fc00::/7`, or `10.77.0.0/24`).
    PrivateEncryptedMesh,
    /// Unbounded wildcard listener (`0.0.0.0` or `::`); always rejected as `Variance::Broken`.
    Wildcard,
    /// Unapproved LAN (such as `192.168.0.0/16`), link-local, or public unicast address; always rejected as `Variance::Broken`.
    UnapprovedExposure,
}

/// Telemetry observation evaluated by [`MeshEndpointAdmission::evaluate`] (ADR 0043).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshEndpointObservation {
    /// Listener bind IPv4 or IPv6 address, if observed.
    pub bind_address: Option<IpAddr>,
    /// POSIX permission bits (octal, e.g. `0o400` or `0o600`) of the bearer-token credential file, if observed.
    pub credential_mode_octal: Option<u16>,
    /// Cryptographic entropy of the bearer token in bytes (`>= 32` required on private mesh), if observed.
    pub token_entropy_bytes: Option<u32>,
    /// Whether the bearer token was passed on the process CLI `argv` (`true` always returns `Variance::Broken`), if observed.
    pub token_passed_via_cli_argv: Option<bool>,
    /// Configured idle model-unload timeout in seconds (`30..=3600`), if observed.
    pub idle_unload_secs: Option<u32>,
    /// Observed free GPU VRAM headroom in MiB (`>= 256` required when active), if observed.
    pub vram_free_mib: Option<u32>,
    /// Observed resident GPU VRAM usage while parked in MiB (`0` permits loopback idle-park admission), if observed.
    pub parked_vram_used_mib: Option<u32>,
}

/// Deterministic rejection reason emitted by [`MeshEndpointAdmission::evaluate`] (ADR 0043).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshEndpointRejectReason {
    /// Required bind address, credential, idle-unload, or VRAM telemetry was missing (`None`) (N13).
    MissingTelemetry,
    /// Wildcard bind (`0.0.0.0` or `::`) is unconditionally forbidden (`Variance::Broken`).
    WildcardBindForbidden,
    /// Unapproved LAN or public unicast bind is unconditionally forbidden (`Variance::Broken`).
    UnapprovedBindExposure,
    /// Bearer token passed via process CLI `argv` leaks via `/proc/<pid>/cmdline` (`Variance::Broken`).
    TokenInCliArgvForbidden,
    /// Credential file permission mode was neither `0o400` nor `0o600` (group/other/exec/special bits set).
    UnsafeCredentialMode,
    /// Bearer token entropy was below `32` bytes.
    InsufficientTokenEntropy,
    /// Configured idle model-unload window fell outside `30..=3600` seconds.
    InvalidIdleUnloadWindow,
    /// Free GPU VRAM headroom was below `256` MiB (and not parked at `0` MiB on loopback).
    InsufficientVramHeadroom,
}

/// Deterministic evaluation report emitted by [`MeshEndpointAdmission::evaluate`] (ADR 0043).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshEndpointAdmissionReport {
    /// True only when bind scope, authentication posture, idle-unload window, and VRAM headroom all pass.
    pub admitted: bool,
    /// Nomos [`Assessment`]: `Satisfied`, `Variance`, or `Indeterminate` (N13).
    pub assessment: Assessment,
    /// Classified bind address scope, or `None` when `bind_address` was not observed.
    pub address_class: Option<BindAddressClass>,
    /// True when private encrypted mesh bearer authentication is required.
    pub auth_required: bool,
    /// True when authentication invariants hold for the bind scope.
    pub auth_valid: bool,
    /// True when `idle_unload_secs` lies inside `30..=3600`.
    pub idle_unload_valid: bool,
    /// True when `vram_free_mib >= 256` (or `parked_vram_used_mib == Some(0)` on loopback).
    pub vram_ready: bool,
    /// First deterministic rejection reason when `admitted == false`.
    pub reject_reason: Option<MeshEndpointRejectReason>,
}

/// Classifies an IPv4 or IPv6 listener bind address into loopback, private encrypted mesh
/// (`100.64.0.0/10`, `fc00::/7`, or `10.77.0.0/24`), wildcard, or unapproved exposure (ADR 0043).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary stack space (zero heap allocations).
#[must_use]
pub const fn classify_bind_address(addr: IpAddr) -> BindAddressClass {
    match addr {
        IpAddr::V4(v4) => {
            if v4.is_unspecified() {
                BindAddressClass::Wildcard
            } else if v4.is_loopback() {
                BindAddressClass::Loopback
            } else {
                let [a, b, c, _] = v4.octets();
                if (a == 100 && matches!(b, 64..=127)) || (a == 10 && b == 77 && c == 0) {
                    BindAddressClass::PrivateEncryptedMesh
                } else {
                    BindAddressClass::UnapprovedExposure
                }
            }
        }
        IpAddr::V6(v6) => {
            if v6.is_unspecified() {
                BindAddressClass::Wildcard
            } else if v6.is_loopback() {
                BindAddressClass::Loopback
            } else if matches!(v6.octets()[0], 0xfc | 0xfd) {
                BindAddressClass::PrivateEncryptedMesh
            } else {
                BindAddressClass::UnapprovedExposure
            }
        }
    }
}

const fn is_strict_credential_mode(mode: u16) -> bool {
    mode == MESH_CREDENTIAL_MODE_READ_ONLY || mode == MESH_CREDENTIAL_MODE_READ_WRITE
}

const fn is_valid_idle_unload_secs(secs: u32) -> bool {
    secs >= MESH_IDLE_UNLOAD_MIN_SECS && secs <= MESH_IDLE_UNLOAD_MAX_SECS
}

const fn missing_mesh_telemetry_report(
    address_class: Option<BindAddressClass>,
    auth_required: bool,
) -> MeshEndpointAdmissionReport {
    MeshEndpointAdmissionReport {
        admitted: false,
        assessment: Assessment::Indeterminate(Reason::CollectionFailed(
            CollectionFailure::Unavailable,
        )),
        address_class,
        auth_required,
        auth_valid: false,
        idle_unload_valid: false,
        vram_ready: false,
        reject_reason: Some(MeshEndpointRejectReason::MissingTelemetry),
    }
}

/// Pure `#![no_std]` authenticated private-mesh serving endpoint and idle-park admission guard (ADR 0043).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MeshEndpointAdmission;

impl MeshEndpointAdmission {
    /// Evaluates IPv4/IPv6 bind exposure, bearer-credential hygiene (`0o400`/`0o600`, `>= 32` bytes
    /// entropy, no CLI `argv` secret), idle-unload bounds (`30..=3600` seconds), and GPU VRAM
    /// headroom (`>= 256` MiB or loopback `parked_vram_used_mib == 0`). Missing telemetry returns
    /// `Assessment::Indeterminate` (N13).
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary stack space (zero heap allocations).
    #[must_use]
    pub fn evaluate(obs: &MeshEndpointObservation) -> MeshEndpointAdmissionReport {
        let Some(bind_address) = obs.bind_address else {
            return missing_mesh_telemetry_report(None, false);
        };

        let address_class = classify_bind_address(bind_address);
        match address_class {
            BindAddressClass::Wildcard => MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::Broken),
                address_class: Some(BindAddressClass::Wildcard),
                auth_required: false,
                auth_valid: false,
                idle_unload_valid: false,
                vram_ready: false,
                reject_reason: Some(MeshEndpointRejectReason::WildcardBindForbidden),
            },
            BindAddressClass::UnapprovedExposure => MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::Broken),
                address_class: Some(BindAddressClass::UnapprovedExposure),
                auth_required: false,
                auth_valid: false,
                idle_unload_valid: false,
                vram_ready: false,
                reject_reason: Some(MeshEndpointRejectReason::UnapprovedBindExposure),
            },
            BindAddressClass::Loopback => Self::evaluate_loopback(obs),
            BindAddressClass::PrivateEncryptedMesh => Self::evaluate_private_mesh(obs),
        }
    }

    fn evaluate_loopback(obs: &MeshEndpointObservation) -> MeshEndpointAdmissionReport {
        if obs.token_passed_via_cli_argv == Some(true) {
            return MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::Broken),
                address_class: Some(BindAddressClass::Loopback),
                auth_required: false,
                auth_valid: false,
                idle_unload_valid: false,
                vram_ready: false,
                reject_reason: Some(MeshEndpointRejectReason::TokenInCliArgvForbidden),
            };
        }

        let Some(idle_secs) = obs.idle_unload_secs else {
            return missing_mesh_telemetry_report(Some(BindAddressClass::Loopback), false);
        };

        let parked_empty = obs.parked_vram_used_mib == Some(0);
        if !parked_empty && obs.vram_free_mib.is_none() {
            return missing_mesh_telemetry_report(Some(BindAddressClass::Loopback), false);
        }

        let idle_unload_valid = is_valid_idle_unload_secs(idle_secs);
        let vram_ready = parked_empty
            || obs
                .vram_free_mib
                .is_some_and(|free| free >= MESH_MIN_VRAM_FREE_MIB);

        if !idle_unload_valid {
            return MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::ValueDiffers),
                address_class: Some(BindAddressClass::Loopback),
                auth_required: false,
                auth_valid: true,
                idle_unload_valid: false,
                vram_ready,
                reject_reason: Some(MeshEndpointRejectReason::InvalidIdleUnloadWindow),
            };
        }

        if !vram_ready {
            return MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::ValueDiffers),
                address_class: Some(BindAddressClass::Loopback),
                auth_required: false,
                auth_valid: true,
                idle_unload_valid: true,
                vram_ready: false,
                reject_reason: Some(MeshEndpointRejectReason::InsufficientVramHeadroom),
            };
        }

        MeshEndpointAdmissionReport {
            admitted: true,
            assessment: Assessment::Satisfied,
            address_class: Some(BindAddressClass::Loopback),
            auth_required: false,
            auth_valid: true,
            idle_unload_valid: true,
            vram_ready: true,
            reject_reason: None,
        }
    }

    fn evaluate_private_mesh(obs: &MeshEndpointObservation) -> MeshEndpointAdmissionReport {
        if obs.token_passed_via_cli_argv == Some(true) {
            return MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::Broken),
                address_class: Some(BindAddressClass::PrivateEncryptedMesh),
                auth_required: true,
                auth_valid: false,
                idle_unload_valid: false,
                vram_ready: false,
                reject_reason: Some(MeshEndpointRejectReason::TokenInCliArgvForbidden),
            };
        }

        let (Some(mode), Some(entropy), Some(false), Some(idle_secs), Some(vram_free)) = (
            obs.credential_mode_octal,
            obs.token_entropy_bytes,
            obs.token_passed_via_cli_argv,
            obs.idle_unload_secs,
            obs.vram_free_mib,
        ) else {
            return missing_mesh_telemetry_report(
                Some(BindAddressClass::PrivateEncryptedMesh),
                true,
            );
        };

        let credential_mode_valid = is_strict_credential_mode(mode);
        let token_entropy_valid = entropy >= MESH_MIN_TOKEN_ENTROPY_BYTES;
        let idle_unload_valid = is_valid_idle_unload_secs(idle_secs);
        let vram_ready = vram_free >= MESH_MIN_VRAM_FREE_MIB;

        if !credential_mode_valid {
            return MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::MetadataDiffers(MetadataField::Mode)),
                address_class: Some(BindAddressClass::PrivateEncryptedMesh),
                auth_required: true,
                auth_valid: false,
                idle_unload_valid,
                vram_ready,
                reject_reason: Some(MeshEndpointRejectReason::UnsafeCredentialMode),
            };
        }

        if !token_entropy_valid {
            return MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::ValueDiffers),
                address_class: Some(BindAddressClass::PrivateEncryptedMesh),
                auth_required: true,
                auth_valid: false,
                idle_unload_valid,
                vram_ready,
                reject_reason: Some(MeshEndpointRejectReason::InsufficientTokenEntropy),
            };
        }

        if !idle_unload_valid {
            return MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::ValueDiffers),
                address_class: Some(BindAddressClass::PrivateEncryptedMesh),
                auth_required: true,
                auth_valid: true,
                idle_unload_valid: false,
                vram_ready,
                reject_reason: Some(MeshEndpointRejectReason::InvalidIdleUnloadWindow),
            };
        }

        if !vram_ready {
            return MeshEndpointAdmissionReport {
                admitted: false,
                assessment: Assessment::Variance(Variance::ValueDiffers),
                address_class: Some(BindAddressClass::PrivateEncryptedMesh),
                auth_required: true,
                auth_valid: true,
                idle_unload_valid: true,
                vram_ready: false,
                reject_reason: Some(MeshEndpointRejectReason::InsufficientVramHeadroom),
            };
        }

        MeshEndpointAdmissionReport {
            admitted: true,
            assessment: Assessment::Satisfied,
            address_class: Some(BindAddressClass::PrivateEncryptedMesh),
            auth_required: true,
            auth_valid: true,
            idle_unload_valid: true,
            vram_ready: true,
            reject_reason: None,
        }
    }
}

/// Maximum allowed evaluation NLL regression in micro-nats (`0.0005` nats, ADR 0044).
pub const RATCHET_MAX_EVAL_NLL_DELTA_MICRO_NATS: i64 = 500;
/// Minimum required free VRAM reserve while actively serving on `g15-01` (`500` MiB, ADR 0044).
pub const RATCHET_MIN_VRAM_FREE_SERVING_MIB: u32 = 500;
/// Two-tier additive deadband and monotonic improvement threshold in basis points (`50` bps, ADR 0044).
pub const RATCHET_DEADBAND_BPS: u32 = 50;

/// Exposure scope of the Realms publication surface evaluated alongside promotion custody (ADR 0044).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealmExposureScope {
    /// Local loopback or private encrypted mesh only.
    PrivateMesh,
    /// Public internet read-only reader surface (`services.nomos.realmsPublicReader`).
    PublicInternet,
}

/// Telemetry observation evaluated by [`MoiricRatchetAndRealmCustody::evaluate`] (ADR 0044).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoiricRatchetCustodyObservation {
    /// Incumbent effective latency in nanoseconds per token (must be `> 0`).
    pub incumbent_ns_per_tok: Option<u64>,
    /// Candidate effective latency in nanoseconds per token (must be `> 0`).
    pub candidate_ns_per_tok: Option<u64>,
    /// Incumbent dual-rail silicon energy in microjoules per task (must be `> 0`).
    pub incumbent_dual_rail_uj_per_task: Option<u64>,
    /// Candidate dual-rail silicon energy in microjoules per task (must be `> 0`).
    pub candidate_dual_rail_uj_per_task: Option<u64>,
    /// Signed candidate-minus-incumbent evaluation NLL delta in micro-nats (`<= 500` required).
    pub eval_nll_delta_micro_nats: Option<i64>,
    /// Observed free VRAM reserve while serving (`>= 500` MiB required).
    pub vram_free_serving_mib: Option<u32>,
    /// Observed retained VRAM while idle-parked (`== 0` MiB required).
    pub vram_idle_parked_mib: Option<u32>,
    /// Whether live dual-rail power telemetry passed unpinned-power verification (`true` required).
    pub unpinned_power_verified: Option<bool>,
    /// Target Realms exposure scope (`PrivateMesh` or `PublicInternet`).
    pub realm_exposure: Option<RealmExposureScope>,
    /// Open file descriptors into the private vault (`== 0` required on `PublicInternet`).
    pub private_vault_fds_open: Option<u32>,
    /// Whether the public Realms database is opened read-only (`true` required on `PublicInternet`).
    pub public_db_readonly: Option<bool>,
    /// Whether any mutation routes are enabled (`false` required on `PublicInternet`).
    pub mutation_routes_enabled: Option<bool>,
    /// Count of public-to-private citation leaks (`== 0` required on `PublicInternet`).
    pub public_to_private_citations: Option<u32>,
}

/// Deterministic rejection reason emitted by [`MoiricRatchetAndRealmCustody::evaluate`] (ADR 0044).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoiricRatchetRejectReason {
    /// Required telemetry field was omitted (`Assessment::Indeterminate`, N13).
    MissingTelemetry,
    /// Open private vault file descriptor on `PublicInternet` (`Assessment::Variance(Variance::Broken)`).
    PrivateVaultFdLeak,
    /// Public Realms database opened writable on `PublicInternet` (`Assessment::Variance(Variance::Broken)`).
    PublicDbNotReadOnly,
    /// Mutation routes enabled on `PublicInternet` (`Assessment::Variance(Variance::Broken)`).
    MutationRoutesEnabled,
    /// Public-to-private citation leak on `PublicInternet` (`Assessment::Variance(Variance::Broken)`).
    PublicToPrivateCitationLeak,
    /// Live dual-rail unpinned power not verified (`Assessment::Variance(Variance::Broken)`).
    UnpinnedPowerUnverified,
    /// Zero incumbent or candidate latency/energy denominator (`Assessment::Variance(Variance::Broken)`).
    NonPositiveSiliconMetric,
    /// Evaluation NLL regression exceeded `+500` micro-nats (`Assessment::Variance(Variance::Broken)`).
    EvalNllRegressionExceeded,
    /// Serving free VRAM reserve fell below `500` MiB (`Assessment::Variance(Variance::Broken)`).
    InsufficientServingVramReserve,
    /// Retained VRAM while idle-parked was non-zero (`Assessment::Variance(Variance::Broken)`).
    IdleParkedVramNonZero,
    /// Primary silicon metric regressed past the `50` bps deadband (`Assessment::Variance(Variance::Broken)`).
    SiliconMetricRegressed,
}

/// Deterministic admission report emitted by [`MoiricRatchetAndRealmCustody::evaluate`] (ADR 0044).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoiricRatchetCustodyReport {
    /// True iff all promotion and custody invariants are satisfied.
    pub admitted: bool,
    /// Nomos assessment (`Satisfied`, `Variance(Variance::Broken)`, or `Indeterminate`).
    pub assessment: Assessment,
    /// Observed target Realms exposure scope when present.
    pub realm_exposure: Option<RealmExposureScope>,
    /// True iff at least one of `(ns_per_tok, dual_rail_uj_per_task)` improved by `>= 50` bps.
    pub ratchet_monotonic_improvement: bool,
    /// True iff both `(ns_per_tok, dual_rail_uj_per_task)` stayed within `+50` bps non-regression.
    pub ratchet_non_regressing: bool,
    /// True iff Realms custody checks passed for `realm_exposure`.
    pub realm_custody_verified: bool,
    /// Concrete rejection or missing-telemetry reason when `admitted == false`.
    pub reject_reason: Option<MoiricRatchetRejectReason>,
}

const fn is_within_ratchet_non_regression_band(incumbent: u64, candidate: u64) -> bool {
    (candidate as u128) * 10_000 <= (incumbent as u128) * (10_000 + RATCHET_DEADBAND_BPS as u128)
}

const fn is_strict_ratchet_improvement(incumbent: u64, candidate: u64) -> bool {
    (candidate as u128) * 10_000 <= (incumbent as u128) * (10_000 - RATCHET_DEADBAND_BPS as u128)
}

const fn missing_ratchet_telemetry_report(
    realm_exposure: Option<RealmExposureScope>,
    realm_custody_verified: bool,
) -> MoiricRatchetCustodyReport {
    MoiricRatchetCustodyReport {
        admitted: false,
        assessment: Assessment::Indeterminate(Reason::CollectionFailed(
            CollectionFailure::Unavailable,
        )),
        realm_exposure,
        ratchet_monotonic_improvement: false,
        ratchet_non_regressing: false,
        realm_custody_verified,
        reject_reason: Some(MoiricRatchetRejectReason::MissingTelemetry),
    }
}

const fn rejected_ratchet_report(
    realm_exposure: Option<RealmExposureScope>,
    ratchet_monotonic_improvement: bool,
    ratchet_non_regressing: bool,
    realm_custody_verified: bool,
    reason: MoiricRatchetRejectReason,
) -> MoiricRatchetCustodyReport {
    MoiricRatchetCustodyReport {
        admitted: false,
        assessment: Assessment::Variance(Variance::Broken),
        realm_exposure,
        ratchet_monotonic_improvement,
        ratchet_non_regressing,
        realm_custody_verified,
        reject_reason: Some(reason),
    }
}

/// Pure `#![no_std]` Moiric promotion ratchet and public Realms custody admission guard (ADR 0044).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MoiricRatchetAndRealmCustody;

impl MoiricRatchetAndRealmCustody {
    /// Evaluates candidate promotion guardrails (`eval_nll_delta <= 500`, `vram_free_serving_mib >= 500`,
    /// `vram_idle_parked_mib == 0`, `unpinned_power_verified == true`, and `50` bps monotonic
    /// improvement or non-regression across `ns_per_tok` and `dual_rail_uj_per_task`) alongside
    /// public-internet Realms custody invariants (`private_vault_fds_open == 0`,
    /// `public_db_readonly == true`, `mutation_routes_enabled == false`, and
    /// `public_to_private_citations == 0`). Missing telemetry returns `Assessment::Indeterminate` (N13).
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary stack space (zero heap allocations).
    #[must_use]
    pub fn evaluate(obs: &MoiricRatchetCustodyObservation) -> MoiricRatchetCustodyReport {
        let Some(exposure) = obs.realm_exposure else {
            return missing_ratchet_telemetry_report(None, false);
        };

        if exposure == RealmExposureScope::PublicInternet
            && let Err(report) = Self::evaluate_public_realm(obs)
        {
            return report;
        }

        let (
            Some(inc_ns),
            Some(cand_ns),
            Some(inc_uj),
            Some(cand_uj),
            Some(nll_delta),
            Some(vram_free),
            Some(vram_idle),
            Some(unpinned_ok),
        ) = (
            obs.incumbent_ns_per_tok,
            obs.candidate_ns_per_tok,
            obs.incumbent_dual_rail_uj_per_task,
            obs.candidate_dual_rail_uj_per_task,
            obs.eval_nll_delta_micro_nats,
            obs.vram_free_serving_mib,
            obs.vram_idle_parked_mib,
            obs.unpinned_power_verified,
        )
        else {
            return missing_ratchet_telemetry_report(Some(exposure), true);
        };

        if !unpinned_ok {
            return rejected_ratchet_report(
                Some(exposure),
                false,
                false,
                true,
                MoiricRatchetRejectReason::UnpinnedPowerUnverified,
            );
        }
        if inc_ns == 0 || cand_ns == 0 || inc_uj == 0 || cand_uj == 0 {
            return rejected_ratchet_report(
                Some(exposure),
                false,
                false,
                true,
                MoiricRatchetRejectReason::NonPositiveSiliconMetric,
            );
        }

        let ns_non_regressing = is_within_ratchet_non_regression_band(inc_ns, cand_ns);
        let uj_non_regressing = is_within_ratchet_non_regression_band(inc_uj, cand_uj);
        let ratchet_non_regressing = ns_non_regressing && uj_non_regressing;
        let ratchet_monotonic_improvement = is_strict_ratchet_improvement(inc_ns, cand_ns)
            || is_strict_ratchet_improvement(inc_uj, cand_uj);

        if nll_delta > RATCHET_MAX_EVAL_NLL_DELTA_MICRO_NATS {
            return rejected_ratchet_report(
                Some(exposure),
                ratchet_monotonic_improvement,
                ratchet_non_regressing,
                true,
                MoiricRatchetRejectReason::EvalNllRegressionExceeded,
            );
        }
        if vram_free < RATCHET_MIN_VRAM_FREE_SERVING_MIB {
            return rejected_ratchet_report(
                Some(exposure),
                ratchet_monotonic_improvement,
                ratchet_non_regressing,
                true,
                MoiricRatchetRejectReason::InsufficientServingVramReserve,
            );
        }
        if vram_idle != 0 {
            return rejected_ratchet_report(
                Some(exposure),
                ratchet_monotonic_improvement,
                ratchet_non_regressing,
                true,
                MoiricRatchetRejectReason::IdleParkedVramNonZero,
            );
        }
        if !ratchet_non_regressing {
            return rejected_ratchet_report(
                Some(exposure),
                ratchet_monotonic_improvement,
                false,
                true,
                MoiricRatchetRejectReason::SiliconMetricRegressed,
            );
        }

        MoiricRatchetCustodyReport {
            admitted: true,
            assessment: Assessment::Satisfied,
            realm_exposure: Some(exposure),
            ratchet_monotonic_improvement,
            ratchet_non_regressing: true,
            realm_custody_verified: true,
            reject_reason: None,
        }
    }

    fn evaluate_public_realm(
        obs: &MoiricRatchetCustodyObservation,
    ) -> Result<(), MoiricRatchetCustodyReport> {
        if obs.private_vault_fds_open.is_some_and(|fds| fds > 0) {
            return Err(rejected_ratchet_report(
                Some(RealmExposureScope::PublicInternet),
                false,
                false,
                false,
                MoiricRatchetRejectReason::PrivateVaultFdLeak,
            ));
        }
        if obs.public_db_readonly == Some(false) {
            return Err(rejected_ratchet_report(
                Some(RealmExposureScope::PublicInternet),
                false,
                false,
                false,
                MoiricRatchetRejectReason::PublicDbNotReadOnly,
            ));
        }
        if obs.mutation_routes_enabled == Some(true) {
            return Err(rejected_ratchet_report(
                Some(RealmExposureScope::PublicInternet),
                false,
                false,
                false,
                MoiricRatchetRejectReason::MutationRoutesEnabled,
            ));
        }
        if obs.public_to_private_citations.is_some_and(|c| c > 0) {
            return Err(rejected_ratchet_report(
                Some(RealmExposureScope::PublicInternet),
                false,
                false,
                false,
                MoiricRatchetRejectReason::PublicToPrivateCitationLeak,
            ));
        }
        if obs.private_vault_fds_open.is_none()
            || obs.public_db_readonly.is_none()
            || obs.mutation_routes_enabled.is_none()
            || obs.public_to_private_citations.is_none()
        {
            return Err(missing_ratchet_telemetry_report(
                Some(RealmExposureScope::PublicInternet),
                false,
            ));
        }
        Ok(())
    }
}
