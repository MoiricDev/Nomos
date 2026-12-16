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
    /// Overlay mesh transport (WireGuard / Tailscale).
    TailscaleOverlay,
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
