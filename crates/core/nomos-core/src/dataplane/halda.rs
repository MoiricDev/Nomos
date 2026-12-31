//! Pure `#![no_std]` Halda-DP heterogeneous edge placement planner (ADR 0039).
//!
//! Balances layer/expert RAM budgets, PCIe/2.5GbE RTT and bandwidth hops, and
//! live Linux Pressure Stall Information (PSI) yield headroom across edge nodes
//! (`g15-01`, `fedora-blade`, and peers) in $O(L \cdot M)$ time and $O(M)$
//! auxiliary stack space with zero heap allocations.

use core::fmt;

/// Maximum edge nodes admitted by [`plan_halda_placement`].
pub const MAX_HALDA_NODES: usize = 16;

/// Maximum model layers admitted by [`plan_halda_placement`].
pub const MAX_HALDA_LAYERS: usize = 128;

/// Basis-point scale for PSI thresholds (`10_000 == 100.00%`).
pub const HALDA_PSI_BPS_SCALE: u16 = 10_000;

/// Bytes per MiB used for integer compute and transfer latency normalization.
pub const HALDA_MIB_BYTES: u64 = 1_048_576;

/// Interconnect class connecting an edge node to the local coordinator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HaldaLinkKind {
    /// Local host PCIe / VRAM tier (exempt from remote RTT ceiling and initial remote hop).
    LocalPcie,
    /// Direct 2.5-Gigabit Ethernet LAN link (for example `g15-01 <-> fedora-blade`).
    Lan25GbE,
    /// Encrypted kernel-WireGuard (`wg-nomos`) overlay mesh transport (`fd4e:6f6d:6f73::/48`).
    WireGuardOverlay,
}

/// Resource, transport, and daily-driver PSI specification for one edge node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HaldaNodeSpec {
    /// Distinct deterministic node identifier (used for tie-breaking).
    pub node_id: u16,
    /// Available RAM or VRAM bytes budgeted for model layers/experts.
    pub ram_budget_bytes: u64,
    /// Interconnect topology class.
    pub link_kind: HaldaLinkKind,
    /// Measured transport round-trip time in microseconds.
    pub rtt_us: u32,
    /// Sustained link bandwidth in MiB/s (must be non-zero).
    pub bandwidth_mb_per_s: u32,
    /// Live PSI `some avg10` in basis points (`0..=10_000`).
    pub psi_some_bps: u16,
    /// Hard PSI yield threshold in basis points (`1..=10_000`); at or above this value the node yields.
    pub psi_yield_threshold_bps: u16,
    /// Compute latency in microseconds per MiB of layer weights (must be non-zero).
    pub compute_us_per_mib: u32,
}

/// Memory footprint and cross-stage activation payload for one model layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HaldaLayerSpec {
    /// Model layer index.
    pub layer_idx: u16,
    /// Layer weight size in bytes (must be non-zero).
    pub weight_bytes: u64,
    /// Routed activation frame payload in bytes transferred on an inter-node hop.
    pub activation_bytes: u32,
}

/// Cluster-wide Halda-DP admission constraints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HaldaPlacementConfig {
    /// Maximum tolerated RTT in microseconds for non-local remote offload nodes.
    pub max_stage_rtt_us: u32,
}

/// Placement summary accumulated for one edge node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HaldaNodeAllocation {
    /// Node identifier copied from [`HaldaNodeSpec::node_id`].
    pub node_id: u16,
    /// Number of layers assigned to this node.
    pub layer_count: u16,
    /// Total layer weight bytes assigned to this node.
    pub assigned_bytes: u64,
    /// Cumulative estimated compute, PSI-penalty, and hop latency in microseconds.
    pub estimated_cost_us: u64,
    /// Whether the node was excluded because its live PSI met or exceeded its yield threshold.
    pub psi_yielded: bool,
    /// Whether the node was excluded because its remote RTT exceeded [`HaldaPlacementConfig::max_stage_rtt_us`].
    pub rtt_excluded: bool,
}

impl HaldaNodeAllocation {
    const EMPTY: Self = Self {
        node_id: 0,
        layer_count: 0,
        assigned_bytes: 0,
        estimated_cost_us: 0,
        psi_yielded: false,
        rtt_excluded: false,
    };
}

/// Deterministic zero-allocation placement plan produced by [`plan_halda_placement`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HaldaPlacementPlan {
    /// Fixed-capacity per-node allocation table (first `node_count` slots populated).
    pub allocations: [HaldaNodeAllocation; MAX_HALDA_NODES],
    /// Number of nodes present in the input slice.
    pub node_count: usize,
    /// Total layers placed across all eligible nodes.
    pub total_layers_placed: usize,
    /// Sum of chosen per-layer stage costs in microseconds.
    pub total_cost_us: u64,
    /// Count of inter-node boundary transitions (including initial dispatch to a remote node).
    pub inter_node_hops: u32,
    /// Number of nodes excluded due to PSI yield headroom.
    pub psi_yielded_nodes: u8,
    /// Number of remote nodes excluded due to exceeding `max_stage_rtt_us`.
    pub rtt_excluded_nodes: u8,
}

impl HaldaPlacementPlan {
    /// Returns the active slice of per-node allocations (`&self.allocations[..self.node_count]`).
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    pub fn active_allocations(&self) -> &[HaldaNodeAllocation] {
        &self.allocations[..self.node_count]
    }
}

/// Failure reasons returned by [`plan_halda_placement`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HaldaPlanError {
    /// Node slice is empty or exceeds [`MAX_HALDA_NODES`].
    InvalidNodeCount,
    /// Layer slice is empty or exceeds [`MAX_HALDA_LAYERS`].
    InvalidLayerCount,
    /// Two nodes share the same [`HaldaNodeSpec::node_id`].
    DuplicateNodeId(u16),
    /// A node declared zero bandwidth, zero compute rate, or out-of-range PSI parameters.
    InvalidNodeSpec(u16),
    /// A layer declared zero weight bytes.
    InvalidLayerSpec(u16),
    /// No node remained eligible after PSI yield, RTT cap, and RAM availability filtering.
    NoEligibleNodes,
    /// Total eligible cluster RAM is smaller than the sum of all layer weights.
    InsufficientClusterRam {
        /// Total bytes required across all layers.
        required_bytes: u64,
        /// Total bytes available across eligible nodes.
        available_bytes: u64,
    },
    /// A single layer could not fit into any remaining eligible node's free RAM budget.
    LayerExceedsSingleNodeRam {
        /// Layer index that could not be placed.
        layer_idx: u16,
        /// Weight bytes of the unplaceable layer.
        weight_bytes: u64,
    },
    /// Integer addition or multiplication exceeded `u64` capacity.
    ArithmeticOverflow,
}

impl fmt::Display for HaldaPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidNodeCount => write!(f, "node count must be in 1..={MAX_HALDA_NODES}"),
            Self::InvalidLayerCount => write!(f, "layer count must be in 1..={MAX_HALDA_LAYERS}"),
            Self::DuplicateNodeId(id) => write!(f, "duplicate Halda node_id {id}"),
            Self::InvalidNodeSpec(id) => write!(f, "invalid specification for Halda node {id}"),
            Self::InvalidLayerSpec(idx) => write!(f, "layer {idx} has zero weight_bytes"),
            Self::NoEligibleNodes => {
                f.write_str("no eligible edge nodes remain after PSI/RTT checks")
            }
            Self::InsufficientClusterRam {
                required_bytes,
                available_bytes,
            } => write!(
                f,
                "insufficient eligible cluster RAM: need {required_bytes} bytes, have {available_bytes}"
            ),
            Self::LayerExceedsSingleNodeRam {
                layer_idx,
                weight_bytes,
            } => write!(
                f,
                "layer {layer_idx} ({weight_bytes} bytes) exceeds remaining RAM on every eligible node"
            ),
            Self::ArithmeticOverflow => f.write_str("arithmetic overflow in Halda-DP cost model"),
        }
    }
}

fn ceil_div_u128(num: u128, den: u128) -> u128 {
    num.div_ceil(den)
}

/// Computes a deterministic heterogeneous edge placement plan balancing node RAM budgets,
/// PCIe/2.5GbE RTT and transfer latency, and daily-driver PSI yield headroom.
///
/// Complexity: $O(L \cdot M)$ time and $O(M)$ auxiliary stack space (zero heap allocations),
/// where $L = \lvert \text{layers} \rvert \le 128$ and $M = \lvert \text{nodes} \rvert \le 16$.
pub fn plan_halda_placement(
    nodes: &[HaldaNodeSpec],
    layers: &[HaldaLayerSpec],
    config: HaldaPlacementConfig,
) -> Result<HaldaPlacementPlan, HaldaPlanError> {
    if nodes.is_empty() || nodes.len() > MAX_HALDA_NODES {
        return Err(HaldaPlanError::InvalidNodeCount);
    }
    if layers.is_empty() || layers.len() > MAX_HALDA_LAYERS {
        return Err(HaldaPlanError::InvalidLayerCount);
    }

    let mut allocations = [HaldaNodeAllocation::EMPTY; MAX_HALDA_NODES];
    let mut eligible = [false; MAX_HALDA_NODES];
    let mut eligible_count = 0usize;
    let mut available_bytes = 0u64;
    let mut psi_yielded_nodes = 0u8;
    let mut rtt_excluded_nodes = 0u8;

    for (j, node) in nodes.iter().enumerate() {
        for prev in &nodes[..j] {
            if prev.node_id == node.node_id {
                return Err(HaldaPlanError::DuplicateNodeId(node.node_id));
            }
        }
        if node.bandwidth_mb_per_s == 0
            || node.compute_us_per_mib == 0
            || node.psi_some_bps > HALDA_PSI_BPS_SCALE
            || node.psi_yield_threshold_bps == 0
            || node.psi_yield_threshold_bps > HALDA_PSI_BPS_SCALE
        {
            return Err(HaldaPlanError::InvalidNodeSpec(node.node_id));
        }

        let psi_yielded = node.psi_some_bps >= node.psi_yield_threshold_bps;
        let rtt_excluded =
            node.link_kind != HaldaLinkKind::LocalPcie && node.rtt_us > config.max_stage_rtt_us;
        if psi_yielded {
            psi_yielded_nodes += 1;
        }
        if rtt_excluded {
            rtt_excluded_nodes += 1;
        }

        let is_eligible = !psi_yielded && !rtt_excluded && node.ram_budget_bytes > 0;
        eligible[j] = is_eligible;
        allocations[j] = HaldaNodeAllocation {
            node_id: node.node_id,
            layer_count: 0,
            assigned_bytes: 0,
            estimated_cost_us: 0,
            psi_yielded,
            rtt_excluded,
        };
        if is_eligible {
            eligible_count += 1;
            available_bytes = available_bytes
                .checked_add(node.ram_budget_bytes)
                .ok_or(HaldaPlanError::ArithmeticOverflow)?;
        }
    }

    let mut required_bytes = 0u64;
    for layer in layers {
        if layer.weight_bytes == 0 {
            return Err(HaldaPlanError::InvalidLayerSpec(layer.layer_idx));
        }
        required_bytes = required_bytes
            .checked_add(layer.weight_bytes)
            .ok_or(HaldaPlanError::ArithmeticOverflow)?;
    }

    if eligible_count == 0 {
        return Err(HaldaPlanError::NoEligibleNodes);
    }
    if available_bytes < required_bytes {
        return Err(HaldaPlanError::InsufficientClusterRam {
            required_bytes,
            available_bytes,
        });
    }

    let mut prev_node: Option<usize> = None;
    let mut total_cost_us = 0u64;
    let mut inter_node_hops = 0u32;

    for layer in layers {
        let mut best: Option<(usize, u64, bool)> = None;

        for (j, node) in nodes.iter().enumerate() {
            if !eligible[j] {
                continue;
            }
            let Some(next_ram) = allocations[j]
                .assigned_bytes
                .checked_add(layer.weight_bytes)
            else {
                continue;
            };
            if next_ram > node.ram_budget_bytes {
                continue;
            }
            let compute_us = ceil_div_u128(
                u128::from(layer.weight_bytes) * u128::from(node.compute_us_per_mib),
                u128::from(HALDA_MIB_BYTES),
            );
            let psi_penalty_us =
                (compute_us * u128::from(node.psi_some_bps)) / u128::from(HALDA_PSI_BPS_SCALE);
            let is_hop = match prev_node {
                Some(p) => p != j,
                None => node.link_kind != HaldaLinkKind::LocalPcie,
            };
            let hop_us = if is_hop {
                let xfer_us = ceil_div_u128(
                    u128::from(layer.activation_bytes) * 1_000_000,
                    u128::from(node.bandwidth_mb_per_s) * u128::from(HALDA_MIB_BYTES),
                );
                u128::from(node.rtt_us) + xfer_us
            } else {
                0
            };
            let step_u128 = compute_us + psi_penalty_us + hop_us;
            let step_cost =
                u64::try_from(step_u128).map_err(|_| HaldaPlanError::ArithmeticOverflow)?;

            let better = match best {
                None => true,
                Some((best_j, best_cost, _)) => {
                    step_cost < best_cost
                        || (step_cost == best_cost && node.node_id < nodes[best_j].node_id)
                }
            };
            if better {
                best = Some((j, step_cost, is_hop));
            }
        }

        let Some((chosen_j, chosen_cost, chosen_hop)) = best else {
            return Err(HaldaPlanError::LayerExceedsSingleNodeRam {
                layer_idx: layer.layer_idx,
                weight_bytes: layer.weight_bytes,
            });
        };

        allocations[chosen_j].assigned_bytes += layer.weight_bytes;
        allocations[chosen_j].layer_count += 1;
        allocations[chosen_j].estimated_cost_us = allocations[chosen_j]
            .estimated_cost_us
            .checked_add(chosen_cost)
            .ok_or(HaldaPlanError::ArithmeticOverflow)?;
        total_cost_us = total_cost_us
            .checked_add(chosen_cost)
            .ok_or(HaldaPlanError::ArithmeticOverflow)?;
        if chosen_hop {
            inter_node_hops += 1;
        }
        prev_node = Some(chosen_j);
    }

    Ok(HaldaPlacementPlan {
        allocations,
        node_count: nodes.len(),
        total_layers_placed: layers.len(),
        total_cost_us,
        inter_node_hops,
        psi_yielded_nodes,
        rtt_excluded_nodes,
    })
}

/// Required NVMe `O_DIRECT` page alignment for `Engram` slabs and cold expert parcels (`4096 B`).
pub const HALDA_ENGRAM_PAGE_BYTES: u64 = 4_096;

/// Measured `g15-01` RTX 3050 Ti BAR1 / VRAM ceiling (`4096 MiB`).
pub const G15_VRAM_BUDGET_BYTES: u64 = 4_096 * HALDA_MIB_BYTES;

/// Measured `g15-01` usable post-BIOS RAM ceiling (`7270 MiB` $\approx$ `7.10 GiB` after iGPU UMA theft).
pub const G15_USABLE_RAM_BYTES: u64 = 7_270 * HALDA_MIB_BYTES;

/// Measured `g15-01` sustained NVMe `O_DIRECT` read throughput (`3359 MiB/s` $\approx$ `3.28 GiB/s`).
pub const G15_NVME_ODIRECT_MIB_PER_S: u32 = 3_359;

/// Three-tier (`VRAM` + `Host RAM` + `NVMe O_DIRECT`) hardware budget envelope for edge placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HaldaThreeTierBudget {
    /// Tier 0 GPU VRAM ceiling in bytes (for example `4096 MiB` on `g15-01`).
    pub t0_vram_budget_bytes: u64,
    /// Tier 1 usable post-BIOS host RAM ceiling in bytes (for example `7.10 GiB` on `g15-01`).
    pub t1_ram_budget_bytes: u64,
    /// Minimum OS/kernel headroom reserved out of `t1_ram_budget_bytes` in bytes.
    pub t1_os_headroom_bytes: u64,
    /// Tier 2 NVMe `O_DIRECT` capacity ceiling in bytes for `Engram` slabs and cold experts.
    pub t2_nvme_budget_bytes: u64,
    /// Sustained NVMe `O_DIRECT` read throughput in MiB/s (must be non-zero).
    pub nvme_odirect_mib_per_s: u32,
    /// Base NVMe `O_DIRECT` command dispatch latency in microseconds.
    pub nvme_base_latency_us: u32,
    /// Layer 0-1 GPU compute window in microseconds hiding Step-0 `Engram` prefetch (must be non-zero).
    pub layer0_1_gpu_compute_us: u32,
}

/// Three-tier workload footprint (`VRAM` trunk + `RAM` MoE pool + `NVMe` Engram).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HaldaThreeTierWorkload {
    /// Tier 0 trunk + DeltaNet/QSA attention + KV state footprint in bytes (must be non-zero).
    pub t0_trunk_and_attention_bytes: u64,
    /// Tier 0 Multi-Token Prediction (MTP) head footprint in bytes.
    pub t0_mtp_head_bytes: u64,
    /// Tier 0 optional VRAM-resident hot expert bytes.
    pub t0_hot_experts_bytes: u64,
    /// Tier 1 pruned 1.58-2 bit expert pool footprint in host RAM in bytes.
    pub t1_expert_pool_bytes: u64,
    /// Number of experts placed in the Tier 1 host RAM pool.
    pub t1_expert_count: u32,
    /// Tier 2 NVMe `Engram` slab footprint in bytes (`4096`-byte aligned, non-zero).
    pub t2_engram_slab_bytes: u64,
    /// Tier 2 optional NVMe cold expert bytes (`4096`-byte aligned).
    pub t2_cold_experts_bytes: u64,
    /// Bytes of `Engram` table placed in Tier 0 VRAM (must be `0`).
    pub engram_vram_bytes: u64,
    /// Bytes of `Engram` table placed in Tier 1 host RAM (must be `0`).
    pub engram_ram_bytes: u64,
    /// `4096`-byte aligned `O_DIRECT` bytes prefetched at Step-0 before Layer 2 (`> 0`).
    pub engram_step0_read_bytes: u64,
}

/// Verified three-tier edge placement plan emitted by [`plan_halda_three_tier`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HaldaThreeTierPlan {
    /// Total Tier 0 VRAM bytes allocated (trunk + DeltaNet/QSA + MTP + hot experts).
    pub t0_vram_used_bytes: u64,
    /// Remaining Tier 0 VRAM headroom in bytes.
    pub t0_vram_free_bytes: u64,
    /// Total Tier 1 host RAM bytes allocated (pruned 1.58-2 bit expert pool).
    pub t1_ram_used_bytes: u64,
    /// Remaining Tier 1 host RAM headroom in bytes (guaranteed `>= t1_os_headroom_bytes`).
    pub t1_ram_headroom_bytes: u64,
    /// Number of experts placed in Tier 1 host RAM.
    pub t1_expert_count: u32,
    /// Total Tier 2 NVMe bytes allocated (`Engram` slab + cold experts).
    pub t2_nvme_used_bytes: u64,
    /// Remaining Tier 2 NVMe capacity in bytes.
    pub t2_nvme_free_bytes: u64,
    /// Confirmed `Engram` Tier 0 VRAM residency (always `0`).
    pub engram_vram_bytes: u64,
    /// Confirmed `Engram` Tier 1 host RAM residency (always `0`).
    pub engram_ram_bytes: u64,
    /// Deterministic Step-0 `O_DIRECT` prefetch latency in microseconds.
    pub step0_engram_prefetch_us: u64,
    /// Compute-hiding slack (`layer0_1_gpu_compute_us - step0_engram_prefetch_us`) in microseconds.
    pub prefetch_slack_us: u64,
}

/// Failure reasons returned by [`plan_halda_three_tier`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HaldaThreeTierError {
    /// Budget declared zero tier capacity, zero NVMe bandwidth, zero compute window, or headroom >= RAM.
    InvalidBudget,
    /// Workload declared zero trunk, zero Engram slab, zero Step-0 read, or inconsistent Tier 1 expert pool.
    InvalidWorkload,
    /// Tier 2 `Engram` slab, cold experts, or Step-0 read is not aligned to `4096` bytes.
    UnalignedNvmeSlab,
    /// `Engram` slab leaked non-zero residency into Tier 0 VRAM or Tier 1 host RAM.
    EngramNotTier2Only {
        /// Non-zero `Engram` bytes requested in Tier 0 VRAM.
        vram_bytes: u64,
        /// Non-zero `Engram` bytes requested in Tier 1 host RAM.
        ram_bytes: u64,
    },
    /// Tier 0 VRAM allocation exceeded `t0_vram_budget_bytes`.
    Tier0VramExceeded {
        /// Total Tier 0 bytes required.
        required_bytes: u64,
        /// Available Tier 0 VRAM ceiling.
        budget_bytes: u64,
    },
    /// Tier 1 host RAM allocation exceeded `t1_ram_budget_bytes - t1_os_headroom_bytes`.
    Tier1RamExceeded {
        /// Total Tier 1 bytes required.
        required_bytes: u64,
        /// Usable Tier 1 RAM budget after reserving OS headroom.
        usable_budget_bytes: u64,
    },
    /// Tier 2 NVMe allocation exceeded `t2_nvme_budget_bytes`.
    Tier2NvmeExceeded {
        /// Total Tier 2 NVMe bytes required.
        required_bytes: u64,
        /// Available Tier 2 NVMe capacity ceiling.
        budget_bytes: u64,
    },
    /// Step-0 `O_DIRECT` prefetch latency met or exceeded the Layer 0-1 GPU compute window.
    EngramPrefetchExceedsComputeWindow {
        /// Computed Step-0 NVMe prefetch latency in microseconds.
        prefetch_us: u64,
        /// Layer 0-1 GPU compute window in microseconds.
        layer0_1_compute_us: u32,
    },
    /// Integer addition or conversion exceeded `u64` capacity.
    ArithmeticOverflow,
}

impl fmt::Display for HaldaThreeTierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBudget => f.write_str("invalid 3-tier Halda hardware budget"),
            Self::InvalidWorkload => f.write_str("invalid 3-tier Halda workload dimensions"),
            Self::UnalignedNvmeSlab => {
                write!(
                    f,
                    "Tier 2 NVMe slab and Step-0 read must be aligned to {HALDA_ENGRAM_PAGE_BYTES} bytes"
                )
            }
            Self::EngramNotTier2Only {
                vram_bytes,
                ram_bytes,
            } => write!(
                f,
                "Engram slab must use 0 B VRAM and 0 B RAM (got {vram_bytes} B VRAM, {ram_bytes} B RAM)"
            ),
            Self::Tier0VramExceeded {
                required_bytes,
                budget_bytes,
            } => write!(
                f,
                "Tier 0 VRAM exceeded: need {required_bytes} bytes, budget is {budget_bytes}"
            ),
            Self::Tier1RamExceeded {
                required_bytes,
                usable_budget_bytes,
            } => write!(
                f,
                "Tier 1 usable RAM exceeded: need {required_bytes} bytes, usable budget is {usable_budget_bytes}"
            ),
            Self::Tier2NvmeExceeded {
                required_bytes,
                budget_bytes,
            } => write!(
                f,
                "Tier 2 NVMe exceeded: need {required_bytes} bytes, budget is {budget_bytes}"
            ),
            Self::EngramPrefetchExceedsComputeWindow {
                prefetch_us,
                layer0_1_compute_us,
            } => write!(
                f,
                "Step-0 Engram prefetch ({prefetch_us} us) must be < Layer 0-1 GPU compute ({layer0_1_compute_us} us)"
            ),
            Self::ArithmeticOverflow => {
                f.write_str("arithmetic overflow in 3-tier Halda placement planner")
            }
        }
    }
}

/// Validates and computes a deterministic 3-tier (`VRAM` + `RAM` + `NVMe Engram`)
/// edge placement plan with zero-VRAM/zero-RAM `Engram` residency and Step-0
/// `O_DIRECT` prefetch latency strictly hidden behind Layer 0-1 GPU compute.
///
/// Complexity: $O(1)$ time and $O(1)$ auxiliary stack space (zero heap allocations).
pub fn plan_halda_three_tier(
    budget: HaldaThreeTierBudget,
    workload: HaldaThreeTierWorkload,
) -> Result<HaldaThreeTierPlan, HaldaThreeTierError> {
    if budget.t0_vram_budget_bytes == 0
        || budget.t1_ram_budget_bytes == 0
        || budget.t1_os_headroom_bytes >= budget.t1_ram_budget_bytes
        || budget.t2_nvme_budget_bytes == 0
        || budget.nvme_odirect_mib_per_s == 0
        || budget.layer0_1_gpu_compute_us == 0
    {
        return Err(HaldaThreeTierError::InvalidBudget);
    }

    let t1_inconsistent = (workload.t1_expert_pool_bytes > 0) != (workload.t1_expert_count > 0);
    if workload.t0_trunk_and_attention_bytes == 0
        || workload.t2_engram_slab_bytes == 0
        || workload.engram_step0_read_bytes == 0
        || t1_inconsistent
    {
        return Err(HaldaThreeTierError::InvalidWorkload);
    }

    if !workload
        .t2_engram_slab_bytes
        .is_multiple_of(HALDA_ENGRAM_PAGE_BYTES)
        || !workload
            .t2_cold_experts_bytes
            .is_multiple_of(HALDA_ENGRAM_PAGE_BYTES)
        || !workload
            .engram_step0_read_bytes
            .is_multiple_of(HALDA_ENGRAM_PAGE_BYTES)
    {
        return Err(HaldaThreeTierError::UnalignedNvmeSlab);
    }

    if workload.engram_vram_bytes != 0 || workload.engram_ram_bytes != 0 {
        return Err(HaldaThreeTierError::EngramNotTier2Only {
            vram_bytes: workload.engram_vram_bytes,
            ram_bytes: workload.engram_ram_bytes,
        });
    }

    let t0_vram_used_bytes = workload
        .t0_trunk_and_attention_bytes
        .checked_add(workload.t0_mtp_head_bytes)
        .and_then(|v| v.checked_add(workload.t0_hot_experts_bytes))
        .ok_or(HaldaThreeTierError::ArithmeticOverflow)?;
    if t0_vram_used_bytes > budget.t0_vram_budget_bytes {
        return Err(HaldaThreeTierError::Tier0VramExceeded {
            required_bytes: t0_vram_used_bytes,
            budget_bytes: budget.t0_vram_budget_bytes,
        });
    }

    let t1_usable_budget_bytes = budget.t1_ram_budget_bytes - budget.t1_os_headroom_bytes;
    let t1_ram_used_bytes = workload.t1_expert_pool_bytes;
    if t1_ram_used_bytes > t1_usable_budget_bytes {
        return Err(HaldaThreeTierError::Tier1RamExceeded {
            required_bytes: t1_ram_used_bytes,
            usable_budget_bytes: t1_usable_budget_bytes,
        });
    }

    let t2_nvme_used_bytes = workload
        .t2_engram_slab_bytes
        .checked_add(workload.t2_cold_experts_bytes)
        .ok_or(HaldaThreeTierError::ArithmeticOverflow)?;
    if t2_nvme_used_bytes > budget.t2_nvme_budget_bytes {
        return Err(HaldaThreeTierError::Tier2NvmeExceeded {
            required_bytes: t2_nvme_used_bytes,
            budget_bytes: budget.t2_nvme_budget_bytes,
        });
    }

    let xfer_us = ceil_div_u128(
        u128::from(workload.engram_step0_read_bytes) * 1_000_000,
        u128::from(budget.nvme_odirect_mib_per_s) * u128::from(HALDA_MIB_BYTES),
    );
    let step0_engram_prefetch_us = u64::try_from(u128::from(budget.nvme_base_latency_us) + xfer_us)
        .map_err(|_| HaldaThreeTierError::ArithmeticOverflow)?;
    if step0_engram_prefetch_us >= u64::from(budget.layer0_1_gpu_compute_us) {
        return Err(HaldaThreeTierError::EngramPrefetchExceedsComputeWindow {
            prefetch_us: step0_engram_prefetch_us,
            layer0_1_compute_us: budget.layer0_1_gpu_compute_us,
        });
    }

    Ok(HaldaThreeTierPlan {
        t0_vram_used_bytes,
        t0_vram_free_bytes: budget.t0_vram_budget_bytes - t0_vram_used_bytes,
        t1_ram_used_bytes,
        t1_ram_headroom_bytes: budget.t1_ram_budget_bytes - t1_ram_used_bytes,
        t1_expert_count: workload.t1_expert_count,
        t2_nvme_used_bytes,
        t2_nvme_free_bytes: budget.t2_nvme_budget_bytes - t2_nvme_used_bytes,
        engram_vram_bytes: 0,
        engram_ram_bytes: 0,
        step0_engram_prefetch_us,
        prefetch_slack_us: u64::from(budget.layer0_1_gpu_compute_us) - step0_engram_prefetch_us,
    })
}

/// Default hard cap on hot experts pinned in Tier 1 host RAM (`128` on `g15-01`).
pub const HALDA_MAX_T1_HOT_EXPERTS: u32 = 128;

/// Post-Von-Neumann cold-slab admission budget (`VRAM` + Top-128 `RAM` + `zram` isolation + `NVMe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColdSlabBudget {
    /// Underlying three-tier hardware envelope (`VRAM`, post-BIOS `RAM` + headroom, `NVMe`).
    pub three_tier: HaldaThreeTierBudget,
    /// Hard cap on hot experts pinned in Tier 1 host RAM (default `128`).
    pub t1_max_hot_experts: u32,
    /// Whether Tier 1 weight/slab allocations are isolated from `zram` swap (`true` required).
    pub t1_zram_isolated: bool,
    /// `LES`/`MTP` lookahead compute overlap window in microseconds hiding cold `SGNTMOE` fetches (`> 0`).
    pub les_mtp_overlap_window_us: u32,
}

/// Post-Von-Neumann cold-slab workload footprint (`SGNTEGRM` + `SkillEngram` + `SGNTMOE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColdSlabWorkload {
    /// Tier 0 trunk + attention + KV state footprint in bytes (`> 0`).
    pub t0_trunk_and_attention_bytes: u64,
    /// Tier 0 Multi-Token Prediction (MTP) head footprint in bytes.
    pub t0_mtp_head_bytes: u64,
    /// Tier 0 optional VRAM-resident hot expert bytes.
    pub t0_hot_experts_bytes: u64,
    /// Tier 1 hot expert pool footprint in host RAM in bytes.
    pub t1_hot_expert_pool_bytes: u64,
    /// Number of hot experts pinned in Tier 1 host RAM (`<= t1_max_hot_experts`).
    pub t1_hot_expert_count: u32,
    /// Bytes of model weights or slabs placed in `zram` swap (must be `0`).
    pub zram_weight_spill_bytes: u64,
    /// Tier 2 NVMe base `SGNTEGRM` slab footprint in bytes (`4096`-byte aligned, `> 0`).
    pub t2_sgntegrm_bytes: u64,
    /// Tier 2 NVMe `SkillEngram` slab footprint in bytes (`4096`-byte aligned).
    pub t2_skill_engram_bytes: u64,
    /// Tier 2 NVMe `SGNTMOE` cold expert slab footprint in bytes (`4096`-byte aligned, `> 0`).
    pub t2_sgntmoe_cold_bytes: u64,
    /// Bytes of `SGNTEGRM` or `SkillEngram` placed in Tier 0 VRAM (must be `0`).
    pub engram_vram_bytes: u64,
    /// Bytes of `SGNTEGRM` or `SkillEngram` placed in Tier 1 host RAM (must be `0`).
    pub engram_ram_bytes: u64,
    /// `4096`-byte aligned Step-0 `O_DIRECT` prefetch bytes (`> 0`).
    pub engram_step0_read_bytes: u64,
    /// `4096`-byte aligned `O_DIRECT` prefetch bytes for a `SGNTMOE` cold expert burst (`> 0`, `<= t2_sgntmoe_cold_bytes`).
    pub cold_expert_prefetch_bytes: u64,
}

/// Verified post-Von-Neumann cold-slab admission plan emitted by [`ColdSlabAdmission::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColdSlabPlan {
    /// Underlying verified three-tier (`VRAM` + `RAM` + `NVMe`) placement plan.
    pub three_tier: HaldaThreeTierPlan,
    /// Verified Tier 2 `SGNTEGRM` bytes.
    pub t2_sgntegrm_bytes: u64,
    /// Verified Tier 2 `SkillEngram` bytes.
    pub t2_skill_engram_bytes: u64,
    /// Verified Tier 2 `SGNTMOE` cold-expert bytes.
    pub t2_sgntmoe_cold_bytes: u64,
    /// Confirmed `zram` weight spill residency (always `0`).
    pub zram_weight_spill_bytes: u64,
    /// Deterministic `SGNTMOE` cold-expert `O_DIRECT` prefetch latency in microseconds.
    pub cold_expert_prefetch_us: u64,
    /// `LES`/`MTP` compute-hiding slack (`les_mtp_overlap_window_us - cold_expert_prefetch_us`) in microseconds.
    pub les_mtp_prefetch_slack_us: u64,
}

/// Failure reasons returned by [`ColdSlabAdmission::evaluate`] and [`admit_cold_slab`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColdSlabError {
    /// Underlying three-tier placement invariant failed.
    ThreeTier(HaldaThreeTierError),
    /// Cold-slab budget declared zero `t1_max_hot_experts` or zero `les_mtp_overlap_window_us`.
    InvalidColdSlabBudget,
    /// Cold-slab workload declared zero `SGNTEGRM`/`SGNTMOE`/prefetch bytes or prefetch > cold slab.
    InvalidColdSlabWorkload,
    /// `SGNTEGRM`, `SkillEngram`, `SGNTMOE`, or cold prefetch read is not aligned to `4096` bytes.
    UnalignedColdSlab,
    /// Tier 1 hot expert count exceeded `t1_max_hot_experts`.
    Tier1HotExpertCapExceeded {
        /// Requested Tier 1 hot experts.
        requested_experts: u32,
        /// Configured Tier 1 hot expert ceiling.
        max_hot_experts: u32,
    },
    /// `zram` isolation is disabled or non-zero weight/slab bytes spilled into `zram`.
    ZramIsolationViolated {
        /// Whether `t1_zram_isolated` was asserted on the host budget.
        zram_isolated: bool,
        /// Non-zero weight or slab bytes observed in `zram`.
        zram_weight_spill_bytes: u64,
    },
    /// Cold-expert `O_DIRECT` prefetch latency met or exceeded the `LES`/`MTP` overlap window.
    LesMtpPrefetchExceedsWindow {
        /// Computed `SGNTMOE` cold-expert prefetch latency in microseconds.
        prefetch_us: u64,
        /// Configured `LES`/`MTP` overlap window in microseconds.
        overlap_window_us: u32,
    },
    /// Integer addition or conversion exceeded `u64` capacity.
    ArithmeticOverflow,
}

impl fmt::Display for ColdSlabError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ThreeTier(err) => write!(f, "three-tier Halda invariant failed: {err}"),
            Self::InvalidColdSlabBudget => {
                f.write_str("cold-slab budget requires non-zero hot-expert cap and LES/MTP window")
            }
            Self::InvalidColdSlabWorkload => f.write_str(
                "cold-slab workload requires non-zero SGNTEGRM, SGNTMOE, and bounded cold prefetch bytes",
            ),
            Self::UnalignedColdSlab => write!(
                f,
                "Tier 2 SGNTEGRM, SkillEngram, SGNTMOE, and cold prefetch must be aligned to {HALDA_ENGRAM_PAGE_BYTES} bytes"
            ),
            Self::Tier1HotExpertCapExceeded {
                requested_experts,
                max_hot_experts,
            } => write!(
                f,
                "Tier 1 hot experts ({requested_experts}) exceed cap ({max_hot_experts})"
            ),
            Self::ZramIsolationViolated {
                zram_isolated,
                zram_weight_spill_bytes,
            } => write!(
                f,
                "zram isolation violated (isolated={zram_isolated}, spill={zram_weight_spill_bytes} B)"
            ),
            Self::LesMtpPrefetchExceedsWindow {
                prefetch_us,
                overlap_window_us,
            } => write!(
                f,
                "cold-expert prefetch ({prefetch_us} us) must be < LES/MTP window ({overlap_window_us} us)"
            ),
            Self::ArithmeticOverflow => {
                f.write_str("arithmetic overflow in cold-slab admission planner")
            }
        }
    }
}

/// Pure `#![no_std]` post-Von-Neumann cold-slab (`SGNTEGRM` + `SkillEngram` + `SGNTMOE`) admission gate (ADR 0041).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ColdSlabAdmission;

impl ColdSlabAdmission {
    /// Evaluates Tier 0 VRAM, Tier 1 Top-128 hot experts with `zram` isolation,
    /// Tier 2 NVMe `SGNTEGRM` + `SkillEngram` + `SGNTMOE` alignment and capacity,
    /// and `LES`/`MTP` cold-expert prefetch overlap latency slack.
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary stack space (zero heap allocations).
    pub fn evaluate(
        budget: ColdSlabBudget,
        workload: ColdSlabWorkload,
    ) -> Result<ColdSlabPlan, ColdSlabError> {
        if budget.t1_max_hot_experts == 0 || budget.les_mtp_overlap_window_us == 0 {
            return Err(ColdSlabError::InvalidColdSlabBudget);
        }
        if workload.t2_sgntegrm_bytes == 0
            || workload.t2_sgntmoe_cold_bytes == 0
            || workload.cold_expert_prefetch_bytes == 0
            || workload.cold_expert_prefetch_bytes > workload.t2_sgntmoe_cold_bytes
        {
            return Err(ColdSlabError::InvalidColdSlabWorkload);
        }
        if !workload
            .t2_sgntegrm_bytes
            .is_multiple_of(HALDA_ENGRAM_PAGE_BYTES)
            || !workload
                .t2_skill_engram_bytes
                .is_multiple_of(HALDA_ENGRAM_PAGE_BYTES)
            || !workload
                .t2_sgntmoe_cold_bytes
                .is_multiple_of(HALDA_ENGRAM_PAGE_BYTES)
            || !workload
                .cold_expert_prefetch_bytes
                .is_multiple_of(HALDA_ENGRAM_PAGE_BYTES)
        {
            return Err(ColdSlabError::UnalignedColdSlab);
        }
        if workload.t1_hot_expert_count > budget.t1_max_hot_experts {
            return Err(ColdSlabError::Tier1HotExpertCapExceeded {
                requested_experts: workload.t1_hot_expert_count,
                max_hot_experts: budget.t1_max_hot_experts,
            });
        }
        if !budget.t1_zram_isolated || workload.zram_weight_spill_bytes != 0 {
            return Err(ColdSlabError::ZramIsolationViolated {
                zram_isolated: budget.t1_zram_isolated,
                zram_weight_spill_bytes: workload.zram_weight_spill_bytes,
            });
        }

        let t2_engram_total_bytes = workload
            .t2_sgntegrm_bytes
            .checked_add(workload.t2_skill_engram_bytes)
            .ok_or(ColdSlabError::ArithmeticOverflow)?;
        let three_tier = plan_halda_three_tier(
            budget.three_tier,
            HaldaThreeTierWorkload {
                t0_trunk_and_attention_bytes: workload.t0_trunk_and_attention_bytes,
                t0_mtp_head_bytes: workload.t0_mtp_head_bytes,
                t0_hot_experts_bytes: workload.t0_hot_experts_bytes,
                t1_expert_pool_bytes: workload.t1_hot_expert_pool_bytes,
                t1_expert_count: workload.t1_hot_expert_count,
                t2_engram_slab_bytes: t2_engram_total_bytes,
                t2_cold_experts_bytes: workload.t2_sgntmoe_cold_bytes,
                engram_vram_bytes: workload.engram_vram_bytes,
                engram_ram_bytes: workload.engram_ram_bytes,
                engram_step0_read_bytes: workload.engram_step0_read_bytes,
            },
        )
        .map_err(ColdSlabError::ThreeTier)?;

        let cold_xfer_us = ceil_div_u128(
            u128::from(workload.cold_expert_prefetch_bytes) * 1_000_000,
            u128::from(budget.three_tier.nvme_odirect_mib_per_s) * u128::from(HALDA_MIB_BYTES),
        );
        let cold_expert_prefetch_us =
            u64::try_from(u128::from(budget.three_tier.nvme_base_latency_us) + cold_xfer_us)
                .map_err(|_| ColdSlabError::ArithmeticOverflow)?;
        if cold_expert_prefetch_us >= u64::from(budget.les_mtp_overlap_window_us) {
            return Err(ColdSlabError::LesMtpPrefetchExceedsWindow {
                prefetch_us: cold_expert_prefetch_us,
                overlap_window_us: budget.les_mtp_overlap_window_us,
            });
        }

        Ok(ColdSlabPlan {
            three_tier,
            t2_sgntegrm_bytes: workload.t2_sgntegrm_bytes,
            t2_skill_engram_bytes: workload.t2_skill_engram_bytes,
            t2_sgntmoe_cold_bytes: workload.t2_sgntmoe_cold_bytes,
            zram_weight_spill_bytes: 0,
            cold_expert_prefetch_us,
            les_mtp_prefetch_slack_us: u64::from(budget.les_mtp_overlap_window_us)
                - cold_expert_prefetch_us,
        })
    }
}

/// Free-function wrapper delegating directly to [`ColdSlabAdmission::evaluate`].
///
/// Complexity: $O(1)$ time and $O(1)$ auxiliary stack space (zero heap allocations).
pub fn admit_cold_slab(
    budget: ColdSlabBudget,
    workload: ColdSlabWorkload,
) -> Result<ColdSlabPlan, ColdSlabError> {
    ColdSlabAdmission::evaluate(budget, workload)
}
