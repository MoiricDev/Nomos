//! Pure `#![no_std]` Mixture-of-Experts (MoE) three-tier placement planner,
//! CPU-versus-PCIe roofline crossover selector, and deterministic fixed-slab
//! NVMe pager state machine (ADR 0035).

use alloc::vec;
use alloc::vec::Vec;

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
