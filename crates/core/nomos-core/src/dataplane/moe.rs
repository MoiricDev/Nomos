//! Pure `#![no_std]` Mixture-of-Experts (MoE) three-tier placement planner,
//! CPU-versus-PCIe roofline crossover selector, and deterministic fixed-slab
//! NVMe pager state machine (ADR 0035).

use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// Fixed-point scale for normalized router gate weights (`10_000` bps = `1.0000`).
pub const GATE_WEIGHT_BPS_SCALE: u16 = 10_000;

/// Default NVMe I/O bandwidth utilization ceiling for look-ahead admission (`7_000` bps = `0.70`).
pub const DEFAULT_IO_UTILIZATION_CAP_BPS: u16 = 7_000;

/// Fixed-point scale for milli-misses per token (`1_000` = `1.000` miss/token).
pub const MILLI_SCALE: u64 = 1_000;

/// Upper bound on DP choice-table cells (`N * (capacity_units + 1)`) in
/// [`plan_mixed_precision_knapsack`] (`64 MiB` of `u8` cells) to prevent
/// caller-sized allocator aborts (ADR 0037).
pub const MAX_KNAPSACK_CELLS: usize = 64 * 1024 * 1024;

/// Minimum contiguous parcel size (`256 KiB`) required to avoid small-transfer
/// fabric sleep penalties and match typical NVMe `MDTS` hardware units.
pub const MIN_HARDWARE_PARCEL_BYTES: u64 = 262_144;

/// Target memory tier assigned to an MoE expert parcel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpertTier {
    /// Permanently resident in high-bandwidth GPU VRAM.
    VramResident,
    /// Resident in dual-registered pinned host RAM (`SlabDmaArena`).
    HostPinnedArena,
    /// Stored on `4096`-byte aligned NVMe storage and paged via `io_uring` `ReadFixed`.
    NvmePaged,
}

/// Execution mode for experts residing in pinned host RAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpertExecutionMode {
    /// Execute cold experts in-place on host CPU SIMD over pinned RAM and
    /// transfer only small activation vectors across PCIe.
    CpuInPlaceAvx,
    /// Stream expert weight slabs asynchronously over PCIe H2D into GPU VRAM
    /// for batched compute.
    GpuAsyncH2dDma,
}

/// Pure input describing host/GPU memory budgets and MoE geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoeTierBudgetInput {
    /// Total usable GPU VRAM in bytes.
    pub usable_vram_bytes: u64,
    /// Bytes reserved in VRAM for shared attention/conv backbone, routers, and KV cache.
    pub shared_backbone_and_kv_bytes: u64,
    /// Capacity of the pinned host-RAM DMA slab arena in bytes.
    pub pinned_ram_arena_bytes: u64,
    /// Number of MoE layers in the checkpoint.
    pub num_moe_layers: u32,
    /// Number of experts per MoE layer.
    pub experts_per_layer: u32,
    /// Size of a single `4096`-byte aligned expert parcel in bytes.
    pub expert_parcel_bytes: u64,
    /// Minimum contiguous parcel size recommended for fabric/NVMe efficiency.
    pub min_parcel_bytes: u64,
}

/// Deterministic three-tier placement plan emitted by [`plan_moe_tier_budget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoeTierPlan {
    /// Total expert count across all MoE layers.
    pub total_experts: u32,
    /// Count of expert parcels pinned in GPU VRAM.
    pub vram_expert_slots: u32,
    /// Count of expert parcels pinned in host RAM (`SlabDmaArena`).
    pub ram_expert_slots: u32,
    /// Count of cold expert parcels spilling to `io_uring` NVMe paging.
    pub nvme_paged_experts: u32,
    /// Total VRAM bytes reserved for backbone, KV cache, and resident experts.
    pub vram_reserved_bytes: u64,
    /// Total pinned host-RAM bytes reserved for arena-resident experts.
    pub ram_reserved_bytes: u64,
    /// True when `expert_parcel_bytes < min_parcel_bytes`.
    pub parcel_below_hardware_floor: bool,
}

/// Bandwidth inputs (in MB/s) for [`select_expert_execution_mode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrossoverInput {
    /// Active token batch size (`>= 1`).
    pub batch_tokens: u32,
    /// Measured host-RAM bandwidth in MB/s.
    pub cpu_ram_bw_mb_s: u64,
    /// Measured PCIe host-to-device DMA bandwidth in MB/s.
    pub pcie_h2d_bw_mb_s: u64,
    /// Theoretical or effective GPU VRAM bandwidth in MB/s.
    pub gpu_vram_bw_mb_s: u64,
}

/// Decision emitted by [`ExpertSlabCache::access`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlabAccessDecision {
    /// Expert parcel is already resident in `slot_index`.
    Hit {
        /// Resident arena slot index.
        slot_index: usize,
    },
    /// Expert parcel missed and must be paged into `slot_index` via `io_uring` `ReadFixed`.
    PageInFixed {
        /// Destination arena slot index.
        slot_index: usize,
        /// Previously resident expert key evicted from `slot_index`, if any.
        evicted_key: Option<u64>,
        /// `4096`-byte aligned file offset on direct storage.
        file_offset_4k: u64,
        /// `4096`-byte aligned byte length to read.
        byte_len_4k: u64,
    },
}

/// Deterministic failure modes for pure MoE planning and slab caching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoePlanError {
    /// `num_moe_layers` or `experts_per_layer` was zero.
    ZeroLayersOrExperts,
    /// Expert parcel length or file offset was zero or not a multiple of `4096` bytes.
    ZeroOrUnalignedExpertParcel,
    /// Shared backbone plus KV cache exceeded usable GPU VRAM.
    BackboneExceedsVram,
    /// Integer multiplication or addition overflowed `u32`/`u64`.
    ArithmeticOverflow,
    /// Batch size or any bandwidth parameter was zero.
    ZeroBatchOrBandwidth,
    /// Slab cache capacity was zero.
    ZeroCacheCapacity,
    /// `min_headroom_bytes` exceeded `safety_headroom_bytes`.
    InvalidHeadroomBounds,
    /// Duplicate `(layer, expert)` entry appeared in pin-manifest candidates.
    DuplicateExpertEntry,
    /// Look-ahead distance, candidate width, or total MoE layer count was zero.
    InvalidLookaheadConfig,
    /// `current_layer` was greater than or equal to `total_moe_layers`.
    LayerOutOfRange,
    /// Normalized gate weight or `tau_bps` exceeded `GATE_WEIGHT_BPS_SCALE` (`10_000`).
    GateWeightOutOfRange,
    /// Mixed-precision knapsack option list was empty, included `Cold`, had zero size units,
    /// or violated strictly increasing tier / non-decreasing size order.
    InvalidKnapsackOption,
    /// No all-resident knapsack assignment fits within `capacity_units` when `allow_cold` is `false`.
    KnapsackInfeasible,
    /// DP table size `N * (capacity_units + 1)` exceeded `MAX_KNAPSACK_CELLS`.
    KnapsackTooLarge,
    /// `max_io_utilization_bps` was zero or exceeded `GATE_WEIGHT_BPS_SCALE` (`10_000`).
    InvalidIoUtilizationCap,
    /// `observed_recall_bps` or `min_recall_bps` exceeded `GATE_WEIGHT_BPS_SCALE` (`10_000`).
    InvalidRecallGate,
}

/// Deterministically partitions MoE expert parcels across VRAM, pinned host RAM,
/// and `io_uring` NVMe paging tiers.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn plan_moe_tier_budget(input: &MoeTierBudgetInput) -> Result<MoeTierPlan, MoePlanError> {
    if input.num_moe_layers == 0 || input.experts_per_layer == 0 {
        return Err(MoePlanError::ZeroLayersOrExperts);
    }
    if input.expert_parcel_bytes == 0 || (input.expert_parcel_bytes & 4095) != 0 {
        return Err(MoePlanError::ZeroOrUnalignedExpertParcel);
    }
    if input.shared_backbone_and_kv_bytes > input.usable_vram_bytes {
        return Err(MoePlanError::BackboneExceedsVram);
    }
    let total_experts = input
        .num_moe_layers
        .checked_mul(input.experts_per_layer)
        .ok_or(MoePlanError::ArithmeticOverflow)?;

    let vram_headroom = input.usable_vram_bytes - input.shared_backbone_and_kv_bytes;
    let vram_expert_slots =
        (vram_headroom / input.expert_parcel_bytes).min(u64::from(total_experts)) as u32;
    let remaining_after_vram = total_experts - vram_expert_slots;

    let ram_expert_slots = (input.pinned_ram_arena_bytes / input.expert_parcel_bytes)
        .min(u64::from(remaining_after_vram)) as u32;
    let nvme_paged_experts = remaining_after_vram - ram_expert_slots;

    let vram_expert_bytes = u64::from(vram_expert_slots)
        .checked_mul(input.expert_parcel_bytes)
        .ok_or(MoePlanError::ArithmeticOverflow)?;
    let vram_reserved_bytes = input
        .shared_backbone_and_kv_bytes
        .checked_add(vram_expert_bytes)
        .ok_or(MoePlanError::ArithmeticOverflow)?;
    let ram_reserved_bytes = u64::from(ram_expert_slots)
        .checked_mul(input.expert_parcel_bytes)
        .ok_or(MoePlanError::ArithmeticOverflow)?;

    Ok(MoeTierPlan {
        total_experts,
        vram_expert_slots,
        ram_expert_slots,
        nvme_paged_experts,
        vram_reserved_bytes,
        ram_reserved_bytes,
        parcel_below_hardware_floor: input.expert_parcel_bytes < input.min_parcel_bytes,
    })
}

/// Selects between in-place host-RAM CPU compute and asynchronous PCIe H2D
/// streaming using exact `u128` roofline cross-multiplication.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn select_expert_execution_mode(
    input: &CrossoverInput,
) -> Result<ExpertExecutionMode, MoePlanError> {
    if input.batch_tokens == 0
        || input.cpu_ram_bw_mb_s == 0
        || input.pcie_h2d_bw_mb_s == 0
        || input.gpu_vram_bw_mb_s == 0
    {
        return Err(MoePlanError::ZeroBatchOrBandwidth);
    }

    let lhs = u128::from(input.batch_tokens)
        * u128::from(input.pcie_h2d_bw_mb_s)
        * u128::from(input.gpu_vram_bw_mb_s);
    let rhs = u128::from(input.cpu_ram_bw_mb_s)
        * (u128::from(input.gpu_vram_bw_mb_s) + u128::from(input.pcie_h2d_bw_mb_s));

    if lhs < rhs {
        Ok(ExpertExecutionMode::CpuInPlaceAvx)
    } else {
        Ok(ExpertExecutionMode::GpuAsyncH2dDma)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ExpertCacheSlot {
    key: u64,
    referenced: bool,
}

/// Fixed-capacity deterministic clock-eviction slab cache for NVMe-paged experts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpertSlabCache {
    slots: Vec<Option<ExpertCacheSlot>>,
    clock_hand: usize,
}

impl ExpertSlabCache {
    /// Allocates a fixed-capacity slab cache with `capacity` slots.
    pub fn try_new(capacity: usize) -> Result<Self, MoePlanError> {
        if capacity == 0 {
            return Err(MoePlanError::ZeroCacheCapacity);
        }
        Ok(Self {
            slots: vec![None; capacity],
            clock_hand: 0,
        })
    }

    /// Resolves `expert_key` against resident slots or selects a deterministic
    /// clock victim for a `4096`-byte aligned `ReadFixed` page-in.
    ///
    /// Complexity: $O(C)$ time, $O(1)$ auxiliary space ($0$ heap allocations).
    pub fn access(
        &mut self,
        expert_key: u64,
        file_offset_4k: u64,
        byte_len_4k: u64,
    ) -> Result<SlabAccessDecision, MoePlanError> {
        if (file_offset_4k & 4095) != 0 || byte_len_4k == 0 || (byte_len_4k & 4095) != 0 {
            return Err(MoePlanError::ZeroOrUnalignedExpertParcel);
        }

        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if let Some(entry) = slot
                && entry.key == expert_key
            {
                entry.referenced = true;
                return Ok(SlabAccessDecision::Hit { slot_index: idx });
            }
        }

        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(ExpertCacheSlot {
                    key: expert_key,
                    referenced: false,
                });
                return Ok(SlabAccessDecision::PageInFixed {
                    slot_index: idx,
                    evicted_key: None,
                    file_offset_4k,
                    byte_len_4k,
                });
            }
        }

        let len = self.slots.len();
        loop {
            let idx = self.clock_hand;
            self.clock_hand = (self.clock_hand + 1) % len;
            if let Some(entry) = self.slots[idx].as_mut() {
                if entry.referenced {
                    entry.referenced = false;
                } else {
                    let evicted = entry.key;
                    *entry = ExpertCacheSlot {
                        key: expert_key,
                        referenced: false,
                    };
                    return Ok(SlabAccessDecision::PageInFixed {
                        slot_index: idx,
                        evicted_key: Some(evicted),
                        file_offset_4k,
                        byte_len_4k,
                    });
                }
            }
        }
    }
}

/// Compact identifier for a single MoE expert `(layer, expert)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExpertId {
    /// MoE layer index.
    pub layer: u16,
    /// Expert index within `layer`.
    pub expert: u16,
}

/// Candidate expert entry for variable-size VRAM pin-manifest planning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpertPinCandidate {
    /// MoE layer index.
    pub layer: u16,
    /// Expert index within `layer`.
    pub expert: u16,
    /// `4096`-byte aligned expert parcel size in bytes.
    pub byte_len_4k: u64,
    /// Calibration routing frequency count (higher ranks earlier for VRAM pinning).
    pub frequency: u64,
}

/// VRAM budget and automatic safety headroom bounds for [`plan_variable_pin_manifest`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinManifestBudget {
    /// Total usable GPU VRAM in bytes.
    pub usable_vram_bytes: u64,
    /// Bytes reserved in VRAM for shared backbone, routers, and KV cache.
    pub shared_backbone_and_kv_bytes: u64,
    /// Target safety headroom reserved in VRAM (bytes).
    pub safety_headroom_bytes: u64,
    /// Minimum required safety headroom in bytes (`<= safety_headroom_bytes`).
    pub min_headroom_bytes: u64,
}

/// Deterministic variable-size VRAM pin manifest emitted by [`plan_variable_pin_manifest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinManifestPlan {
    /// Experts selected for VRAM pinning in descending frequency, ascending `(layer, expert)` order.
    pub pinned: Vec<ExpertPinCandidate>,
    /// Number of candidate experts left cold in host RAM or NVMe tiers.
    pub cold_experts: usize,
    /// Total VRAM bytes consumed by `pinned` experts.
    pub pinned_bytes: u64,
    /// Total VRAM bytes reserved (`shared_backbone_and_kv_bytes + pinned_bytes + effective_headroom_bytes`).
    pub vram_reserved_bytes: u64,
    /// Effective safety headroom bytes applied after any automatic shrink.
    pub effective_headroom_bytes: u64,
    /// True when `safety_headroom_bytes` was automatically shrunk to `min_headroom_bytes`.
    pub headroom_shrunk: bool,
}

/// Configuration for router look-ahead prefetching ([`plan_lookahead_prefetch`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LookaheadConfig {
    /// Look-ahead distance in MoE layers (`>= 1`).
    pub distance: u16,
    /// Maximum number of ranked router candidates to consider (`>= 1`).
    pub candidate_width: usize,
    /// Total number of MoE layers in the model (`>= 1`).
    pub total_moe_layers: u16,
}

/// Deterministic prefetch plan emitted by [`plan_lookahead_prefetch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookaheadPrefetchPlan {
    /// Target future MoE layer (`current_layer + distance`), or `None` when past the final layer.
    pub target_layer: Option<u16>,
    /// Ordered, deduplicated cold expert IDs to prefetch for `target_layer`.
    pub to_prefetch: Vec<ExpertId>,
}

/// Execution decision emitted by [`evaluate_cold_expert_skip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColdSkipDecision {
    /// Execute the routed expert.
    Execute,
    /// Skip the cold expert because its normalized gate weight is strictly below `tau_bps`.
    SkipCold,
}

/// Deterministically plans a variable-size VRAM pin manifest by frequency ranking
/// with automatic safety-headroom shrinking (ADR 0036).
///
/// Complexity: $O(N \log N)$ time, $O(N)$ auxiliary space for $N$ candidates.
pub fn plan_variable_pin_manifest(
    budget: &PinManifestBudget,
    candidates: &[ExpertPinCandidate],
) -> Result<PinManifestPlan, MoePlanError> {
    if budget.min_headroom_bytes > budget.safety_headroom_bytes {
        return Err(MoePlanError::InvalidHeadroomBounds);
    }
    if budget.shared_backbone_and_kv_bytes > budget.usable_vram_bytes {
        return Err(MoePlanError::BackboneExceedsVram);
    }
    let available = budget.usable_vram_bytes - budget.shared_backbone_and_kv_bytes;
    if available < budget.min_headroom_bytes {
        return Err(MoePlanError::BackboneExceedsVram);
    }

    let (effective_headroom_bytes, headroom_shrunk) = if available < budget.safety_headroom_bytes {
        (budget.min_headroom_bytes, true)
    } else {
        (budget.safety_headroom_bytes, false)
    };
    let expert_budget = available - effective_headroom_bytes;

    let mut seen = BTreeSet::new();
    for candidate in candidates {
        if candidate.byte_len_4k == 0 || (candidate.byte_len_4k & 4095) != 0 {
            return Err(MoePlanError::ZeroOrUnalignedExpertParcel);
        }
        if !seen.insert((candidate.layer, candidate.expert)) {
            return Err(MoePlanError::DuplicateExpertEntry);
        }
    }

    let mut ranked = candidates.to_vec();
    ranked.sort_unstable_by(|a, b| {
        b.frequency
            .cmp(&a.frequency)
            .then_with(|| a.layer.cmp(&b.layer))
            .then_with(|| a.expert.cmp(&b.expert))
    });

    let mut pinned = Vec::new();
    let mut pinned_bytes = 0_u64;
    let mut cold_experts = 0_usize;
    for candidate in ranked {
        let next = pinned_bytes
            .checked_add(candidate.byte_len_4k)
            .ok_or(MoePlanError::ArithmeticOverflow)?;
        if next <= expert_budget {
            pinned_bytes = next;
            pinned.push(candidate);
        } else {
            cold_experts += 1;
        }
    }

    let vram_reserved_bytes = budget
        .shared_backbone_and_kv_bytes
        .checked_add(pinned_bytes)
        .and_then(|v| v.checked_add(effective_headroom_bytes))
        .ok_or(MoePlanError::ArithmeticOverflow)?;

    Ok(PinManifestPlan {
        pinned,
        cold_experts,
        pinned_bytes,
        vram_reserved_bytes,
        effective_headroom_bytes,
        headroom_shrunk,
    })
}

/// Schedules deterministic look-ahead expert prefetches at distance `d >= 1`
/// and width `w >= 1`, deduplicating against VRAM-pinned and resident slots (ADR 0036).
///
/// Complexity: $O((P + R + W) \log(P + R + W))$ time, $O(P + R + W)$ auxiliary space,
/// where $P$ = `vram_pinned.len()`, $R$ = `resident_slots.len()`, and
/// $W = \min(\text{predicted\_experts.len()}, \text{candidate\_width})$.
pub fn plan_lookahead_prefetch(
    config: &LookaheadConfig,
    current_layer: u16,
    predicted_experts: &[u16],
    vram_pinned: &[ExpertId],
    resident_slots: &[ExpertId],
) -> Result<LookaheadPrefetchPlan, MoePlanError> {
    if config.distance == 0 || config.candidate_width == 0 || config.total_moe_layers == 0 {
        return Err(MoePlanError::InvalidLookaheadConfig);
    }
    if current_layer >= config.total_moe_layers {
        return Err(MoePlanError::LayerOutOfRange);
    }
    let Some(target_layer) = current_layer
        .checked_add(config.distance)
        .filter(|&t| t < config.total_moe_layers)
    else {
        return Ok(LookaheadPrefetchPlan {
            target_layer: None,
            to_prefetch: Vec::new(),
        });
    };

    let mut excluded = BTreeSet::new();
    for id in vram_pinned {
        if id.layer == target_layer {
            excluded.insert(id.expert);
        }
    }
    for id in resident_slots {
        if id.layer == target_layer {
            excluded.insert(id.expert);
        }
    }

    let mut to_prefetch = Vec::new();
    for &expert in predicted_experts.iter().take(config.candidate_width) {
        if excluded.insert(expert) {
            to_prefetch.push(ExpertId {
                layer: target_layer,
                expert,
            });
        }
    }

    Ok(LookaheadPrefetchPlan {
        target_layer: Some(target_layer),
        to_prefetch,
    })
}

/// Evaluates whether a routed expert executes or is skipped under a fixed-point
/// basis-point gate-weight threshold (`tau_bps` in `0..=10_000`) (ADR 0036).
///
/// VRAM-resident experts always execute. Cold experts (`HostPinnedArena` or
/// `NvmePaged`) are skipped if and only if `normalized_gate_weight_bps < tau_bps`.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn evaluate_cold_expert_skip(
    tier: ExpertTier,
    normalized_gate_weight_bps: u16,
    tau_bps: u16,
) -> Result<ColdSkipDecision, MoePlanError> {
    if normalized_gate_weight_bps > GATE_WEIGHT_BPS_SCALE || tau_bps > GATE_WEIGHT_BPS_SCALE {
        return Err(MoePlanError::GateWeightOutOfRange);
    }
    match tier {
        ExpertTier::VramResident => Ok(ColdSkipDecision::Execute),
        ExpertTier::HostPinnedArena | ExpertTier::NvmePaged => {
            if normalized_gate_weight_bps < tau_bps {
                Ok(ColdSkipDecision::SkipCold)
            } else {
                Ok(ColdSkipDecision::Execute)
            }
        }
    }
}

/// Residency and quantization precision tier chosen by [`plan_mixed_precision_knapsack`] (ADR 0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResidencyPrecisionTier {
    /// Expert remains cold in host RAM or NVMe (zero VRAM units, zero gain).
    Cold,
    /// Expert is resident in VRAM at the lowest compact precision tier.
    VramLow,
    /// Expert is resident in VRAM at the medium precision tier.
    VramMid,
    /// Expert is resident in VRAM at the highest precision tier.
    VramHigh,
}

/// Quantized VRAM capacity budget for [`plan_mixed_precision_knapsack`] (ADR 0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnapsackBudget {
    /// Total quantized VRAM capacity in units of `unit_bytes`.
    pub capacity_units: u32,
    /// Byte size of one quantized capacity unit (non-zero multiple of `4096` bytes;
    /// intended default `65_536` bytes for multi-gigabyte VRAM budgets).
    pub unit_bytes: u64,
    /// Whether `ResidencyPrecisionTier::Cold` (zero VRAM units) is permitted.
    /// When `false`, every expert must receive a resident tier or planning fails
    /// with [`MoePlanError::KnapsackInfeasible`].
    pub allow_cold: bool,
}

/// A single resident precision option for an expert in [`plan_mixed_precision_knapsack`] (ADR 0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnapsackTierOption {
    /// Target resident precision tier (`VramLow`, `VramMid`, or `VramHigh`).
    pub tier: ResidencyPrecisionTier,
    /// Quantized VRAM units required (`>= 1`).
    pub size_units: u32,
    /// Per-activation sensitivity gain in micro-nats (`10^-6` nats).
    pub gain_micro_nats: u64,
}

/// Candidate expert with `Q0.16` routing weight and up to three resident precision options (ADR 0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnapsackExpertCandidate {
    /// Expert identifier `(layer, expert)`.
    pub id: ExpertId,
    /// Unsigned `Q0.16` routing weight (`0..=65_535`). Callers whose `gain_micro_nats`
    /// already integrate routing frequency pass `u16::MAX` (`65_535`).
    pub routing_weight_q16: u16,
    /// Up to three strictly ordered resident precision options (`VramLow` < `VramMid` < `VramHigh`)
    /// with `size_units >= 1` and non-decreasing sizes.
    pub resident_options: [Option<KnapsackTierOption>; 3],
}

/// Single expert tier assignment emitted by [`plan_mixed_precision_knapsack`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnapsackAssignment {
    /// Expert identifier in canonical ascending `(layer, expert)` order.
    pub id: ExpertId,
    /// Selected residency and precision tier.
    pub tier: ResidencyPrecisionTier,
    /// Quantized VRAM units consumed by `tier` (`0` for `Cold`).
    pub size_units: u32,
    /// Exact weighted score (`u128::from(routing_weight_q16) * u128::from(gain_micro_nats)`).
    pub weighted_score: u128,
}

/// Deterministic mixed-precision residency plan emitted by [`plan_mixed_precision_knapsack`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnapsackPlan {
    /// Per-expert tier assignments in ascending `(layer, expert)` order.
    pub assignments: Vec<KnapsackAssignment>,
    /// Minimum total quantized VRAM units achieving `total_weighted_score`.
    pub used_units: u32,
    /// Total VRAM bytes consumed (`used_units * unit_bytes`).
    pub used_bytes: u64,
    /// Global optimal sum of `Q0.16 * micro-nats` weighted scores.
    pub total_weighted_score: u128,
}

/// Policy governing how skipped cold experts are handled in [`apply_cold_skip_policy`] (ADR 0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColdSkipPolicy {
    /// Drop skipped cold experts without modifying surviving gate weights.
    Drop,
    /// Drop skipped cold experts and renormalize surviving gate weights to `10_000` bps.
    Renormalize,
    /// Replace each skipped cold expert with the highest-ranked unused resident substitute.
    RankSubstitute,
}

/// A single router-selected expert with its residency tier and basis-point gate weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoutedExpert {
    /// Expert identifier.
    pub id: ExpertId,
    /// Current residency tier.
    pub tier: ExpertTier,
    /// Normalized router gate weight in basis points (`0..=10_000`).
    pub gate_weight_bps: u16,
}

/// Deterministic routing plan emitted by [`apply_cold_skip_policy`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColdSkipPlan {
    /// Experts scheduled to execute with their effective basis-point gate weights.
    pub active: Vec<RoutedExpert>,
    /// Cold experts skipped by the policy.
    pub skipped: Vec<ExpertId>,
    /// Number of skipped cold experts replaced under `ColdSkipPolicy::RankSubstitute`.
    pub substituted_count: usize,
}

/// Pure fixed-point inputs for I/O-budgeted look-ahead prefetch admission (ADR 0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LookaheadAdmissionInput {
    /// Expected cold expert misses per token in fixed-point milli-misses
    /// (`1_000` = `1.000` miss/token; e.g. `3_700` = `3.700` misses/token).
    pub expected_misses_milli_per_token: u64,
    /// `4096`-byte aligned expert parcel size in bytes.
    pub parcel_bytes_4k: u64,
    /// Target decode throughput in tokens per second (`>= 1`).
    pub tok_per_sec: u64,
    /// Sustainable NVMe read bandwidth in bytes per second (`>= 1`).
    pub nvme_bw_bytes_per_sec: u64,
    /// Maximum allowed NVMe bandwidth utilization in basis points (`1..=10_000`).
    pub max_io_utilization_bps: u16,
    /// Measured look-ahead predictor recall in basis points (`0..=10_000`).
    pub observed_recall_bps: u16,
    /// Minimum required look-ahead predictor recall in basis points (`0..=10_000`).
    pub min_recall_bps: u16,
}

/// Admission decision emitted by [`admit_lookahead_prefetch`] (ADR 0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookaheadAdmissionDecision {
    /// Both the NVMe I/O bandwidth ceiling and look-ahead recall gate are satisfied.
    Admit {
        /// Required NVMe read bandwidth in bytes per second.
        required_bw_bytes_per_sec: u128,
        /// Permitted NVMe read bandwidth ceiling in bytes per second.
        allowed_bw_bytes_per_sec: u128,
    },
    /// Denied because required NVMe read bandwidth exceeds the utilization ceiling.
    DenyIoBudgetExceeded {
        /// Required NVMe read bandwidth in bytes per second.
        required_bw_bytes_per_sec: u128,
        /// Permitted NVMe read bandwidth ceiling in bytes per second.
        allowed_bw_bytes_per_sec: u128,
    },
    /// Denied because observed look-ahead predictor recall is strictly below `min_recall_bps`.
    DenyRecallBelowGate {
        /// Observed recall in basis points.
        observed_recall_bps: u16,
        /// Minimum required recall in basis points.
        min_recall_bps: u16,
    },
}

/// Solves the exact mixed-precision residency knapsack in integer `Q0.16`
/// routing weights and micro-nat sensitivity gains (ADR 0037).
///
/// Candidates are canonically ordered by ascending `(layer, expert)` before
/// dynamic programming so outputs are invariant to input order. At each DP
/// state `(item i, exact capacity c)`, tiers are evaluated in ascending
/// [`ResidencyPrecisionTier`] order (`Cold` when `allow_cold` is `true`, then
/// `VramLow`, `VramMid`, `VramHigh`) and updated only on strict score
/// improvement (`cand > best`). Across final capacities `0..=capacity_units`,
/// strict score improvement selects the minimum total `used_units`.
///
/// Complexity: $O(N \cdot C + N \log N)$ time, $O(N \cdot C)$ auxiliary space
/// (bounded by [`MAX_KNAPSACK_CELLS`]) for $N$ expert candidates and $C$
/// quantized capacity units.
pub fn plan_mixed_precision_knapsack(
    budget: &KnapsackBudget,
    candidates: &[KnapsackExpertCandidate],
) -> Result<KnapsackPlan, MoePlanError> {
    if budget.unit_bytes == 0 || (budget.unit_bytes & 4095) != 0 {
        return Err(MoePlanError::ZeroOrUnalignedExpertParcel);
    }

    let mut seen = BTreeSet::new();
    for candidate in candidates {
        let mut count = 0_usize;
        let mut prev_tier: Option<ResidencyPrecisionTier> = None;
        let mut prev_units = 0_u32;
        for opt in candidate.resident_options.into_iter().flatten() {
            if opt.tier == ResidencyPrecisionTier::Cold || opt.size_units == 0 {
                return Err(MoePlanError::InvalidKnapsackOption);
            }
            if let Some(pt) = prev_tier
                && (opt.tier <= pt || opt.size_units < prev_units)
            {
                return Err(MoePlanError::InvalidKnapsackOption);
            }
            prev_tier = Some(opt.tier);
            prev_units = opt.size_units;
            count += 1;
        }
        if count == 0 {
            return Err(MoePlanError::InvalidKnapsackOption);
        }
        if !seen.insert(candidate.id) {
            return Err(MoePlanError::DuplicateExpertEntry);
        }
    }

    if candidates.is_empty() {
        return Ok(KnapsackPlan {
            assignments: Vec::new(),
            used_units: 0,
            used_bytes: 0,
            total_weighted_score: 0,
        });
    }

    let cap = budget.capacity_units as usize;
    let stride = cap.checked_add(1).ok_or(MoePlanError::ArithmeticOverflow)?;
    let n = candidates.len();
    let total_cells = n
        .checked_mul(stride)
        .ok_or(MoePlanError::ArithmeticOverflow)?;
    if total_cells > MAX_KNAPSACK_CELLS {
        return Err(MoePlanError::KnapsackTooLarge);
    }

    let mut sorted = candidates.to_vec();
    sorted.sort_unstable_by_key(|a| a.id);

    let mut dp_prev: Vec<Option<u128>> = vec![None; stride];
    dp_prev[0] = Some(0);
    let mut dp_curr: Vec<Option<u128>> = vec![None; stride];
    let mut choices = vec![0_u8; total_cells];

    for (idx, candidate) in sorted.iter().enumerate() {
        dp_curr.fill(None);
        let row_offset = idx * stride;

        if budget.allow_cold {
            for cap_idx in 0..=cap {
                if let Some(prev) = dp_prev[cap_idx] {
                    dp_curr[cap_idx] = Some(prev);
                    choices[row_offset + cap_idx] = 0;
                }
            }
        }

        for (slot_idx, opt_slot) in candidate.resident_options.iter().enumerate() {
            let Some(opt) = opt_slot else {
                continue;
            };
            let opt_units = opt.size_units as usize;
            let opt_score =
                u128::from(candidate.routing_weight_q16) * u128::from(opt.gain_micro_nats);
            if opt_units > cap {
                continue;
            }
            for cap_idx in opt_units..=cap {
                if let Some(prev) = dp_prev[cap_idx - opt_units] {
                    let cand = prev
                        .checked_add(opt_score)
                        .ok_or(MoePlanError::ArithmeticOverflow)?;
                    if dp_curr[cap_idx].is_none_or(|best| cand > best) {
                        dp_curr[cap_idx] = Some(cand);
                        choices[row_offset + cap_idx] = (slot_idx as u8) + 1;
                    }
                }
            }
        }
        core::mem::swap(&mut dp_prev, &mut dp_curr);
    }

    let mut best_choice: Option<(usize, u128)> = None;
    for (cap_idx, &score_opt) in dp_prev.iter().enumerate() {
        if let Some(score) = score_opt
            && best_choice.is_none_or(|(_, best_score)| score > best_score)
        {
            best_choice = Some((cap_idx, score));
        }
    }
    let Some((best_cap, best_score)) = best_choice else {
        return Err(MoePlanError::KnapsackInfeasible);
    };

    let mut assignments = Vec::with_capacity(n);
    let mut rem = best_cap;
    let mut used_units = 0_u32;
    for idx in (0..n).rev() {
        let candidate = sorted[idx];
        let tier_code = choices[idx * stride + rem];
        let (tier, size_units, weighted_score) = if tier_code == 0 {
            (ResidencyPrecisionTier::Cold, 0, 0)
        } else if let Some(opt) = candidate.resident_options[(tier_code - 1) as usize] {
            rem -= opt.size_units as usize;
            let score = u128::from(candidate.routing_weight_q16) * u128::from(opt.gain_micro_nats);
            (opt.tier, opt.size_units, score)
        } else {
            (ResidencyPrecisionTier::Cold, 0, 0)
        };
        used_units = used_units
            .checked_add(size_units)
            .ok_or(MoePlanError::ArithmeticOverflow)?;
        assignments.push(KnapsackAssignment {
            id: candidate.id,
            tier,
            size_units,
            weighted_score,
        });
    }
    assignments.reverse();

    let used_bytes = u64::from(used_units)
        .checked_mul(budget.unit_bytes)
        .ok_or(MoePlanError::ArithmeticOverflow)?;

    Ok(KnapsackPlan {
        assignments,
        used_units,
        used_bytes,
        total_weighted_score: best_score,
    })
}

/// Applies a [`ColdSkipPolicy`] (`Drop`, `Renormalize`, or `RankSubstitute`)
/// across a token's routed experts, reusing [`evaluate_cold_expert_skip`] (ADR 0037).
///
/// Under `RankSubstitute`, only unused substitutes from the same layer
/// (`sub_id.layer == skipped.layer`) that are not already in `routed` (neither
/// active nor skipped cold) are eligible.
///
/// Complexity: $O((K + S) \log(K + S) + K \cdot S)$ time, $O(K)$ auxiliary space
/// for $K$ routed experts and $S$ resident substitutes.
pub fn apply_cold_skip_policy(
    policy: ColdSkipPolicy,
    routed: &[RoutedExpert],
    tau_bps: u16,
    resident_substitutes: &[ExpertId],
) -> Result<ColdSkipPlan, MoePlanError> {
    if tau_bps > GATE_WEIGHT_BPS_SCALE {
        return Err(MoePlanError::GateWeightOutOfRange);
    }

    let mut used_ids = BTreeSet::new();
    let mut decisions = Vec::with_capacity(routed.len());
    for entry in routed {
        if !used_ids.insert(entry.id) {
            return Err(MoePlanError::DuplicateExpertEntry);
        }
        let decision = evaluate_cold_expert_skip(entry.tier, entry.gate_weight_bps, tau_bps)?;
        decisions.push(decision);
    }

    let mut active = Vec::with_capacity(routed.len());
    let mut skipped = Vec::new();

    match policy {
        ColdSkipPolicy::RankSubstitute => {
            let mut substituted_count = 0_usize;
            for (entry, &decision) in routed.iter().zip(decisions.iter()) {
                match decision {
                    ColdSkipDecision::Execute => active.push(*entry),
                    ColdSkipDecision::SkipCold => {
                        skipped.push(entry.id);
                        if let Some(sub_id) = resident_substitutes
                            .iter()
                            .copied()
                            .find(|id| id.layer == entry.id.layer && !used_ids.contains(id))
                        {
                            used_ids.insert(sub_id);
                            active.push(RoutedExpert {
                                id: sub_id,
                                tier: ExpertTier::VramResident,
                                gate_weight_bps: entry.gate_weight_bps,
                            });
                            substituted_count += 1;
                        }
                    }
                }
            }
            Ok(ColdSkipPlan {
                active,
                skipped,
                substituted_count,
            })
        }
        ColdSkipPolicy::Drop | ColdSkipPolicy::Renormalize => {
            for (entry, &decision) in routed.iter().zip(decisions.iter()) {
                match decision {
                    ColdSkipDecision::Execute => active.push(*entry),
                    ColdSkipDecision::SkipCold => skipped.push(entry.id),
                }
            }
            if policy == ColdSkipPolicy::Renormalize {
                let sum: u32 = active.iter().map(|e| u32::from(e.gate_weight_bps)).sum();
                if sum > 0 {
                    renormalize_bps_largest_remainder(&mut active, sum);
                }
            }
            Ok(ColdSkipPlan {
                active,
                skipped,
                substituted_count: 0,
            })
        }
    }
}

fn renormalize_bps_largest_remainder(active: &mut [RoutedExpert], sum: u32) {
    let sum_u64 = u64::from(sum);
    let scale_u64 = u64::from(GATE_WEIGHT_BPS_SCALE);
    let mut remainders = Vec::with_capacity(active.len());
    let mut floor_sum = 0_u16;

    for (idx, entry) in active.iter_mut().enumerate() {
        let numer = u64::from(entry.gate_weight_bps) * scale_u64;
        let floor_val = (numer / sum_u64) as u16;
        let rem = numer % sum_u64;
        entry.gate_weight_bps = floor_val;
        floor_sum += floor_val;
        remainders.push((idx, rem, entry.id));
    }

    let deficit = usize::from(GATE_WEIGHT_BPS_SCALE - floor_sum);
    remainders.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
    for &(idx, _, _) in remainders.iter().take(deficit) {
        active[idx].gate_weight_bps += 1;
    }
}

/// Evaluates whether look-ahead prefetching satisfies both the fixed-point NVMe
/// I/O bandwidth utilization ceiling and the predictor recall gate (ADR 0037).
///
/// Checks `expected_misses_milli_per_token * parcel_bytes_4k * tok_per_sec * 10_000
/// <= nvme_bw_bytes_per_sec * max_io_utilization_bps * 1_000` in exact `u128`
/// arithmetic before evaluating `observed_recall_bps >= min_recall_bps`.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn admit_lookahead_prefetch(
    input: &LookaheadAdmissionInput,
) -> Result<LookaheadAdmissionDecision, MoePlanError> {
    if input.parcel_bytes_4k == 0 || (input.parcel_bytes_4k & 4095) != 0 {
        return Err(MoePlanError::ZeroOrUnalignedExpertParcel);
    }
    if input.tok_per_sec == 0 || input.nvme_bw_bytes_per_sec == 0 {
        return Err(MoePlanError::ZeroBatchOrBandwidth);
    }
    if input.max_io_utilization_bps == 0 || input.max_io_utilization_bps > GATE_WEIGHT_BPS_SCALE {
        return Err(MoePlanError::InvalidIoUtilizationCap);
    }
    if input.observed_recall_bps > GATE_WEIGHT_BPS_SCALE
        || input.min_recall_bps > GATE_WEIGHT_BPS_SCALE
    {
        return Err(MoePlanError::InvalidRecallGate);
    }

    let raw_milli_bw = u128::from(input.expected_misses_milli_per_token)
        .checked_mul(u128::from(input.parcel_bytes_4k))
        .and_then(|v| v.checked_mul(u128::from(input.tok_per_sec)))
        .ok_or(MoePlanError::ArithmeticOverflow)?;
    let lhs = raw_milli_bw
        .checked_mul(u128::from(GATE_WEIGHT_BPS_SCALE))
        .ok_or(MoePlanError::ArithmeticOverflow)?;
    let allowed_scaled =
        u128::from(input.nvme_bw_bytes_per_sec) * u128::from(input.max_io_utilization_bps);
    let rhs = allowed_scaled * u128::from(MILLI_SCALE);
    let required_bw_bytes_per_sec = raw_milli_bw.div_ceil(u128::from(MILLI_SCALE));
    let allowed_bw_bytes_per_sec = allowed_scaled / u128::from(GATE_WEIGHT_BPS_SCALE);

    if lhs > rhs {
        return Ok(LookaheadAdmissionDecision::DenyIoBudgetExceeded {
            required_bw_bytes_per_sec,
            allowed_bw_bytes_per_sec,
        });
    }
    if input.observed_recall_bps < input.min_recall_bps {
        return Ok(LookaheadAdmissionDecision::DenyRecallBelowGate {
            observed_recall_bps: input.observed_recall_bps,
            min_recall_bps: input.min_recall_bps,
        });
    }

    Ok(LookaheadAdmissionDecision::Admit {
        required_bw_bytes_per_sec,
        allowed_bw_bytes_per_sec,
    })
}

/// Minimum required Tier 0 GPU VRAM free headroom reserve for three-pipe co-execution (`256 MiB`) (ADR 0042).
pub const THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES: u64 = 256 * 1_024 * 1_024;

/// Mandatory `O_DIRECT` alignment granularity for Tier 2 NVMe expert slabs (`4096` bytes) (ADR 0042).
pub const THREE_PIPE_NVME_ALIGN_BYTES: u64 = 4_096;

/// Hardware memory budgets for [`admit_three_pipe_experts`] (`T0` VRAM, `T1` Host RAM, `T2` NVMe) (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreePipeBudget {
    /// Total usable Tier 0 GPU VRAM budget in bytes (for example `4096 MiB` on `g15-01`).
    pub t0_vram_budget_bytes: u64,
    /// Minimum required free Tier 0 VRAM headroom reserve in bytes (must be `>= 256 MiB`).
    pub t0_min_vram_headroom_bytes: u64,
    /// Total usable Tier 1 host RAM budget in bytes (for example `7270 MiB` on `g15-01`).
    pub t1_ram_budget_bytes: u64,
    /// Operating-system headroom reserved in Tier 1 host RAM in bytes.
    pub t1_os_headroom_bytes: u64,
    /// Total Tier 2 NVMe budget in bytes for cold expert slabs.
    pub t2_nvme_budget_bytes: u64,
}

/// Proposed three-pipe (`T0 || T1 || T2`) MoE expert placement evaluated by [`admit_three_pipe_experts`] (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreePipeExpertPlacement {
    /// Number of MoE layers sharing this per-layer tier partition (`>= 1`).
    pub num_moe_layers: u32,
    /// Total experts per MoE layer (`>= 1`, for example `256`).
    pub total_experts_per_layer: u32,
    /// Hot experts per layer pinned in Tier 0 GPU VRAM.
    pub t0_vram_experts: u32,
    /// Warm experts per layer resident in Tier 1 host RAM.
    pub t1_ram_experts: u32,
    /// Cold experts per layer streamed from Tier 2 NVMe via `O_DIRECT`.
    pub t2_nvme_experts: u32,
    /// Tier 0 VRAM bytes for shared trunk/backbone weights.
    pub t0_trunk_bytes: u64,
    /// Tier 0 VRAM bytes for Multi-Token Prediction (MTP) head weights.
    pub t0_mtp_bytes: u64,
    /// Tier 0 VRAM bytes for recurrent state (for example Gated DeltaNet / SSM state).
    pub t0_state_bytes: u64,
    /// Tier 0 VRAM bytes for attention key-value cache.
    pub t0_kv_bytes: u64,
    /// Byte size per Tier 0 VRAM expert (`>= 1` when `t0_vram_experts > 0`).
    pub t0_expert_bytes: u64,
    /// Byte size per Tier 1 host RAM expert (`>= 1` when `t1_ram_experts > 0`).
    pub t1_expert_bytes: u64,
    /// Byte size per Tier 2 NVMe cold expert slab (non-zero multiple of `4096` bytes when `t2_nvme_experts > 0`).
    pub t2_nvme_slab_bytes_per_expert: u64,
    /// Starting byte offset of the Tier 2 NVMe slab region (must be a multiple of `4096` bytes).
    pub t2_nvme_slab_offset_bytes: u64,
}

/// Verified three-pipe (`T0 || T1 || T2`) expert admission plan emitted by [`admit_three_pipe_experts`] (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreePipeAdmissionPlan {
    /// Total experts partitioned per layer (`t0 + t1 + t2 == total_experts_per_layer`).
    pub total_experts_per_layer: u32,
    /// Total experts across all MoE layers (`num_moe_layers * total_experts_per_layer`).
    pub total_experts: u64,
    /// Total Tier 0 GPU VRAM used across trunk, MTP, state, KV cache, and `T0` experts.
    pub t0_vram_used_bytes: u64,
    /// Remaining free Tier 0 GPU VRAM headroom (`>= t0_min_vram_headroom_bytes >= 256 MiB`).
    pub t0_vram_free_bytes: u64,
    /// Total Tier 1 host RAM used by `T1` experts across all layers.
    pub t1_ram_used_bytes: u64,
    /// Remaining Tier 1 host RAM headroom above `t1_os_headroom_bytes`.
    pub t1_ram_free_bytes: u64,
    /// Total `4 KiB`-aligned Tier 2 NVMe bytes required by `T2` cold expert slabs.
    pub t2_nvme_used_bytes: u64,
    /// Remaining Tier 2 NVMe budget bytes.
    pub t2_nvme_free_bytes: u64,
}

/// Deterministic rejection reasons for [`admit_three_pipe_experts`] (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreePipeAdmissionError {
    /// Zero tier budget, `t0_min_vram_headroom_bytes < 256 MiB`, or headroom exceeded tier capacity.
    InvalidBudget,
    /// Zero layers, zero experts per layer, or zero per-expert byte size for a populated tier.
    InvalidPlacement,
    /// `t0_vram_experts + t1_ram_experts + t2_nvme_experts != total_experts_per_layer`.
    ExpertPartitionMismatch {
        /// Sum of `t0_vram_experts + t1_ram_experts + t2_nvme_experts`.
        partitioned_experts: u64,
        /// Declared `total_experts_per_layer`.
        total_experts_per_layer: u32,
    },
    /// Tier 0 VRAM usage leaves strictly less than `t0_min_vram_headroom_bytes` (`>= 256 MiB`) free.
    Tier0VramHeadroomInsufficient {
        /// Total Tier 0 VRAM required (trunk + MTP + state + KV + `T0` experts).
        required_bytes: u64,
        /// Maximum usable Tier 0 VRAM after reserving `t0_min_vram_headroom_bytes`.
        usable_budget_bytes: u64,
    },
    /// Tier 1 host RAM usage exceeds `t1_ram_budget_bytes - t1_os_headroom_bytes`.
    Tier1RamExceeded {
        /// Total Tier 1 host RAM required across all layers.
        required_bytes: u64,
        /// Usable Tier 1 host RAM after subtracting `t1_os_headroom_bytes`.
        usable_budget_bytes: u64,
    },
    /// Tier 2 NVMe slab offset or per-expert slab size is not `4096`-byte `O_DIRECT` aligned.
    UnalignedTier2NvmeSlab,
    /// Tier 2 NVMe cold expert slabs exceed `t2_nvme_budget_bytes`.
    Tier2NvmeExceeded {
        /// Total Tier 2 NVMe bytes required across all layers.
        required_bytes: u64,
        /// Declared Tier 2 NVMe budget in bytes.
        budget_bytes: u64,
    },
    /// Checked `u64` integer addition or multiplication overflowed.
    ArithmeticOverflow,
}

impl fmt::Display for ThreePipeAdmissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBudget => f.write_str("invalid three-pipe hardware memory budget"),
            Self::InvalidPlacement => f.write_str("invalid three-pipe MoE expert placement"),
            Self::ExpertPartitionMismatch {
                partitioned_experts,
                total_experts_per_layer,
            } => write!(
                f,
                "three-pipe expert partition mismatch: {partitioned_experts} != {total_experts_per_layer}"
            ),
            Self::Tier0VramHeadroomInsufficient {
                required_bytes,
                usable_budget_bytes,
            } => write!(
                f,
                "Tier 0 VRAM headroom insufficient: required {required_bytes} B > usable {usable_budget_bytes} B"
            ),
            Self::Tier1RamExceeded {
                required_bytes,
                usable_budget_bytes,
            } => write!(
                f,
                "Tier 1 host RAM exceeded: required {required_bytes} B > usable {usable_budget_bytes} B"
            ),
            Self::UnalignedTier2NvmeSlab => write!(
                f,
                "Tier 2 NVMe slab size and offset must be aligned to {THREE_PIPE_NVME_ALIGN_BYTES} bytes"
            ),
            Self::Tier2NvmeExceeded {
                required_bytes,
                budget_bytes,
            } => write!(
                f,
                "Tier 2 NVMe budget exceeded: required {required_bytes} B > budget {budget_bytes} B"
            ),
            Self::ArithmeticOverflow => f.write_str("arithmetic overflow in three-pipe admission"),
        }
    }
}

impl ThreePipeExpertPlacement {
    /// Evaluates three-pipe (`T0 || T1 || T2`) MoE expert admission deterministically
    /// with zero heap allocations.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary stack space.
    pub fn admit(
        &self,
        budget: &ThreePipeBudget,
    ) -> Result<ThreePipeAdmissionPlan, ThreePipeAdmissionError> {
        admit_three_pipe_experts(budget, self)
    }
}

/// Evaluates three-pipe (`T0` VRAM, `T1` host RAM, `T2` NVMe) MoE expert admission (ADR 0042).
///
/// Enforces per-layer partition conservation (`t0 + t1 + t2 == total_experts_per_layer`),
/// `>= 256 MiB` free Tier 0 VRAM headroom after trunk + MTP + state + KV + `T0` experts,
/// Tier 1 host RAM headroom, and `4096`-byte `O_DIRECT` alignment on Tier 2 NVMe slabs.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary stack space (zero heap allocations).
pub fn admit_three_pipe_experts(
    budget: &ThreePipeBudget,
    placement: &ThreePipeExpertPlacement,
) -> Result<ThreePipeAdmissionPlan, ThreePipeAdmissionError> {
    if budget.t0_vram_budget_bytes == 0
        || budget.t0_min_vram_headroom_bytes < THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES
        || budget.t0_min_vram_headroom_bytes > budget.t0_vram_budget_bytes
        || budget.t1_ram_budget_bytes == 0
        || budget.t1_os_headroom_bytes > budget.t1_ram_budget_bytes
        || budget.t2_nvme_budget_bytes == 0
    {
        return Err(ThreePipeAdmissionError::InvalidBudget);
    }

    if placement.num_moe_layers == 0
        || placement.total_experts_per_layer == 0
        || (placement.t0_vram_experts > 0 && placement.t0_expert_bytes == 0)
        || (placement.t1_ram_experts > 0 && placement.t1_expert_bytes == 0)
    {
        return Err(ThreePipeAdmissionError::InvalidPlacement);
    }

    let partitioned_experts = u64::from(placement.t0_vram_experts)
        + u64::from(placement.t1_ram_experts)
        + u64::from(placement.t2_nvme_experts);
    if partitioned_experts != u64::from(placement.total_experts_per_layer) {
        return Err(ThreePipeAdmissionError::ExpertPartitionMismatch {
            partitioned_experts,
            total_experts_per_layer: placement.total_experts_per_layer,
        });
    }

    let align_mask = THREE_PIPE_NVME_ALIGN_BYTES - 1;
    if (placement.t2_nvme_slab_offset_bytes & align_mask) != 0
        || (placement.t2_nvme_slab_bytes_per_expert & align_mask) != 0
        || (placement.t2_nvme_experts > 0 && placement.t2_nvme_slab_bytes_per_expert == 0)
    {
        return Err(ThreePipeAdmissionError::UnalignedTier2NvmeSlab);
    }

    let layers = u64::from(placement.num_moe_layers);
    let total_experts = layers
        .checked_mul(u64::from(placement.total_experts_per_layer))
        .ok_or(ThreePipeAdmissionError::ArithmeticOverflow)?;

    let t0_experts_total = layers
        .checked_mul(u64::from(placement.t0_vram_experts))
        .ok_or(ThreePipeAdmissionError::ArithmeticOverflow)?;
    let t0_experts_bytes = t0_experts_total
        .checked_mul(placement.t0_expert_bytes)
        .ok_or(ThreePipeAdmissionError::ArithmeticOverflow)?;
    let t0_vram_used_bytes = placement
        .t0_trunk_bytes
        .checked_add(placement.t0_mtp_bytes)
        .and_then(|v| v.checked_add(placement.t0_state_bytes))
        .and_then(|v| v.checked_add(placement.t0_kv_bytes))
        .and_then(|v| v.checked_add(t0_experts_bytes))
        .ok_or(ThreePipeAdmissionError::ArithmeticOverflow)?;

    let t0_usable_budget = budget.t0_vram_budget_bytes - budget.t0_min_vram_headroom_bytes;
    if t0_vram_used_bytes > t0_usable_budget {
        return Err(ThreePipeAdmissionError::Tier0VramHeadroomInsufficient {
            required_bytes: t0_vram_used_bytes,
            usable_budget_bytes: t0_usable_budget,
        });
    }
    let t0_vram_free_bytes = budget.t0_vram_budget_bytes - t0_vram_used_bytes;

    let t1_experts_total = layers
        .checked_mul(u64::from(placement.t1_ram_experts))
        .ok_or(ThreePipeAdmissionError::ArithmeticOverflow)?;
    let t1_ram_used_bytes = t1_experts_total
        .checked_mul(placement.t1_expert_bytes)
        .ok_or(ThreePipeAdmissionError::ArithmeticOverflow)?;
    let t1_usable_budget = budget.t1_ram_budget_bytes - budget.t1_os_headroom_bytes;
    if t1_ram_used_bytes > t1_usable_budget {
        return Err(ThreePipeAdmissionError::Tier1RamExceeded {
            required_bytes: t1_ram_used_bytes,
            usable_budget_bytes: t1_usable_budget,
        });
    }
    let t1_ram_free_bytes = t1_usable_budget - t1_ram_used_bytes;

    let t2_experts_total = layers
        .checked_mul(u64::from(placement.t2_nvme_experts))
        .ok_or(ThreePipeAdmissionError::ArithmeticOverflow)?;
    let t2_nvme_used_bytes = t2_experts_total
        .checked_mul(placement.t2_nvme_slab_bytes_per_expert)
        .ok_or(ThreePipeAdmissionError::ArithmeticOverflow)?;
    if t2_nvme_used_bytes > budget.t2_nvme_budget_bytes {
        return Err(ThreePipeAdmissionError::Tier2NvmeExceeded {
            required_bytes: t2_nvme_used_bytes,
            budget_bytes: budget.t2_nvme_budget_bytes,
        });
    }
    let t2_nvme_free_bytes = budget.t2_nvme_budget_bytes - t2_nvme_used_bytes;

    Ok(ThreePipeAdmissionPlan {
        total_experts_per_layer: placement.total_experts_per_layer,
        total_experts,
        t0_vram_used_bytes,
        t0_vram_free_bytes,
        t1_ram_used_bytes,
        t1_ram_free_bytes,
        t2_nvme_used_bytes,
        t2_nvme_free_bytes,
    })
}
