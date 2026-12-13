//! Hub-and-spoke WireGuard peer-set compilation and leased IPv4 bridge state.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::mesh::MeshDomainError;
use crate::mesh::address::{
    MESH_ULA_PREFIX, compile_addresses, derive_node_ipv6_in, format_ipv6, format_ula_cidr,
};
use crate::offload::budget::{
    BudgetDecision, BudgetRejectReason, BudgetSnapshot, evaluate_admission,
};
use crate::resource::Digest;
use crate::time::ClockStamp;

/// Default WireGuard `PersistentKeepalive` interval (in seconds) for NATed edge/ephemeral peers.
pub const EDGE_KEEPALIVE_SECS: u16 = 25;

/// Role of a node in the hub-and-spoke control mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MeshRole {
    /// Always-reachable hub node (e.g. Always Free GCP `e2-micro`).
    Hub,
    /// Persistent edge host (Loom or Cell) behind NAT or firewall.
    Edge,
    /// Ephemeral cloud worker (e.g. Spot offload instance).
    Ephemeral,
}

/// Transport protocol for a Canon-declared mesh firewall flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FlowProtocol {
    /// Transmission Control Protocol.
    Tcp,
    /// User Datagram Protocol.
    Udp,
}

impl FlowProtocol {
    /// Lowercase `nftables` protocol keyword.
    #[must_use]
    pub const fn as_nft_str(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
}

/// A Canon-declared inbound flow permitted on the `wg-nomos` interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MeshFlow {
    /// Transport protocol.
    pub protocol: FlowProtocol,
    /// Destination port on the local host.
    pub port: u16,
    /// Optional source role restriction (`None` permits any mesh ULA peer).
    pub source_role: Option<MeshRole>,
}

/// Desired specification of one node in the mesh Canon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshNodeSpec {
    /// Unique canonical node identifier (e.g. `"hub-1"`, `"cell-01"`).
    pub node_id: String,
    /// 16-bit site identifier embedded into the ULA `/64` subnet.
    pub site_id: u16,
    /// 32-byte digest of the node's WireGuard public key.
    pub pubkey_digest: Digest,
    /// Topological role in the mesh.
    pub role: MeshRole,
    /// Optional public `host:port` endpoint (present for `Hub` nodes).
    pub endpoint: Option<String>,
    /// Whether the node has been revoked and must be excluded from all peer sets.
    pub revoked: bool,
}

/// Canonicalized mesh desired intent.
///
/// Construction sorts nodes by `node_id` and sorts/deduplicates flows so
/// downstream compilation and rendering are independent of caller insertion order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshCanon {
    ula_prefix: [u8; 6],
    nodes: Vec<MeshNodeSpec>,
    flows: Vec<MeshFlow>,
}

impl MeshCanon {
    /// Builds a canonicalized [`MeshCanon`] using the default [`MESH_ULA_PREFIX`].
    ///
    /// Complexity: $O(\lvert P \rvert \log \lvert P \rvert + \lvert F \rvert \log \lvert F \rvert)$ time.
    #[must_use]
    pub fn new(mut nodes: Vec<MeshNodeSpec>, mut flows: Vec<MeshFlow>) -> Self {
        nodes.sort_by(|a, b| a.node_id.cmp(&b.node_id));
        flows.sort();
        flows.dedup();
        Self {
            ula_prefix: MESH_ULA_PREFIX,
            nodes,
            flows,
        }
    }

    /// Builds a canonicalized [`MeshCanon`] with an explicit RFC 4193 `/48` ULA prefix.
    ///
    /// Rejects prefixes whose first octet is not `0xfd` with [`MeshDomainError::InvalidUlaPrefix`].
    ///
    /// Complexity: $O(\lvert P \rvert \log \lvert P \rvert + \lvert F \rvert \log \lvert F \rvert)$ time.
    pub fn with_ula_prefix(
        mut nodes: Vec<MeshNodeSpec>,
        mut flows: Vec<MeshFlow>,
        ula_prefix: [u8; 6],
    ) -> Result<Self, MeshDomainError> {
        if ula_prefix[0] != 0xfd {
            return Err(MeshDomainError::InvalidUlaPrefix(ula_prefix));
        }
        nodes.sort_by(|a, b| a.node_id.cmp(&b.node_id));
        flows.sort();
        flows.dedup();
        Ok(Self {
            ula_prefix,
            nodes,
            flows,
        })
    }

    /// Configured 48-bit RFC 4193 ULA prefix for this mesh.
    #[must_use]
    pub const fn ula_prefix(&self) -> [u8; 6] {
        self.ula_prefix
    }

    /// Canonical node specifications, sorted by `node_id`.
    #[must_use]
    pub fn nodes(&self) -> &[MeshNodeSpec] {
        &self.nodes
    }

    /// Canonical inbound flows, sorted and deduplicated.
    #[must_use]
    pub fn flows(&self) -> &[MeshFlow] {
        &self.flows
    }
}

/// Compiled WireGuard peer configuration for one remote peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledPeer {
    /// Remote peer identifier.
    pub node_id: String,
    /// Remote peer role.
    pub role: MeshRole,
    /// Remote peer public-key digest.
    pub pubkey_digest: Digest,
    /// Optional remote endpoint (`host:port`).
    pub endpoint: Option<String>,
    /// WireGuard `AllowedIPs` CIDR list.
    pub allowed_ips: Vec<String>,
    /// Optional `PersistentKeepalive` interval in seconds.
    pub persistent_keepalive_secs: Option<u16>,
}

/// Compiles the deterministic WireGuard peer set for `local_node_id`.
///
/// - Rejects any address collision or duplicate node ID in `canon`.
/// - Excludes all revoked nodes (and returns an empty peer set if `local_node_id` is revoked).
/// - `Hub` nodes peer with every non-revoked node using `/128` `AllowedIPs`.
/// - `Edge` and `Ephemeral` nodes peer with `Hub` nodes using `fd4e:6f6d:6f73::/48`
///   and `persistent_keepalive_secs = Some(25)`.
///
/// Complexity: $O(\lvert P \rvert \log \lvert P \rvert)$ time, $O(\lvert P \rvert)$ auxiliary space.
pub fn compile_peer_set(
    canon: &MeshCanon,
    local_node_id: &str,
) -> Result<Vec<CompiledPeer>, MeshDomainError> {
    let _ = compile_addresses(canon)?;

    let local = canon
        .nodes()
        .iter()
        .find(|n| n.node_id == local_node_id)
        .ok_or_else(|| MeshDomainError::UnknownLocalNode(String::from(local_node_id)))?;

    if local.revoked {
        return Ok(Vec::new());
    }

    let ula_prefix = canon.ula_prefix();
    let ula_cidr = format_ula_cidr(ula_prefix);
    let mut peers = Vec::new();
    for remote in canon.nodes() {
        if remote.revoked || remote.node_id == local.node_id {
            continue;
        }
        match (local.role, remote.role) {
            (MeshRole::Hub, _) => {
                let ip = derive_node_ipv6_in(ula_prefix, remote.site_id, remote.pubkey_digest);
                peers.push(CompiledPeer {
                    node_id: remote.node_id.clone(),
                    role: remote.role,
                    pubkey_digest: remote.pubkey_digest,
                    endpoint: remote.endpoint.clone(),
                    allowed_ips: vec![format!("{}/128", format_ipv6(ip))],
                    persistent_keepalive_secs: None,
                });
            }
            (MeshRole::Edge | MeshRole::Ephemeral, MeshRole::Hub) => {
                peers.push(CompiledPeer {
                    node_id: remote.node_id.clone(),
                    role: remote.role,
                    pubkey_digest: remote.pubkey_digest,
                    endpoint: remote.endpoint.clone(),
                    allowed_ips: vec![ula_cidr.clone()],
                    persistent_keepalive_secs: Some(EDGE_KEEPALIVE_SECS),
                });
            }
            (MeshRole::Edge | MeshRole::Ephemeral, MeshRole::Edge | MeshRole::Ephemeral) => {}
        }
    }

    Ok(peers)
}

/// Leased on-demand IPv4 bridge state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ipv4BridgeState {
    /// Bridge is disabled.
    Off,
    /// Bridge is active until `expires` with `reserved_micro_usd` held in budget.
    Active {
        /// Suspend- and reboot-aware expiration deadline.
        expires: ClockStamp,
        /// Micro-USD reserved against the K4 budget gate.
        reserved_micro_usd: u64,
    },
}

/// Input event driving [`step_ipv4_bridge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ipv4BridgeInput {
    /// Periodic or post-resume clock tick.
    Tick {
        /// Current host clock reading.
        now: ClockStamp,
    },
    /// Request to activate or renew the IPv4 bridge lease.
    Activate {
        /// Current host clock reading.
        now: ClockStamp,
        /// Requested lease expiration deadline.
        expires: ClockStamp,
        /// Current K4 micro-USD budget snapshot.
        budget: BudgetSnapshot,
        /// Worst-case reservation cost in micro-USD.
        worst_case_uusd: u64,
        /// Current day of month (`1..=31`).
        day_of_month: u32,
    },
    /// Explicit operator or reconciler deactivation.
    Deactivate,
}

/// Errors returned by [`step_ipv4_bridge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ipv4BridgeError {
    /// K4 budget gate rejected the bridge lease activation.
    BudgetRejected(BudgetRejectReason),
    /// Requested `expires` deadline is already expired at `now`.
    AlreadyExpired,
}

/// Advances [`Ipv4BridgeState`] deterministically using [`ClockStamp::is_expired_at`]
/// and [`evaluate_admission`].
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn step_ipv4_bridge(
    state: &Ipv4BridgeState,
    input: Ipv4BridgeInput,
) -> Result<Ipv4BridgeState, Ipv4BridgeError> {
    match input {
        Ipv4BridgeInput::Tick { now } => match *state {
            Ipv4BridgeState::Off => Ok(Ipv4BridgeState::Off),
            Ipv4BridgeState::Active { expires, .. } if expires.is_expired_at(now) => {
                Ok(Ipv4BridgeState::Off)
            }
            active @ Ipv4BridgeState::Active { .. } => Ok(active),
        },
        Ipv4BridgeInput::Activate {
            now,
            expires,
            budget,
            worst_case_uusd,
            day_of_month,
        } => {
            if expires.is_expired_at(now) {
                return Err(Ipv4BridgeError::AlreadyExpired);
            }
            match evaluate_admission(&budget, worst_case_uusd, day_of_month) {
                BudgetDecision::Admit {
                    worst_case_uusd, ..
                } => Ok(Ipv4BridgeState::Active {
                    expires,
                    reserved_micro_usd: worst_case_uusd,
                }),
                BudgetDecision::Reject(reason) => Err(Ipv4BridgeError::BudgetRejected(reason)),
            }
        }
        Ipv4BridgeInput::Deactivate => Ok(Ipv4BridgeState::Off),
    }
}
