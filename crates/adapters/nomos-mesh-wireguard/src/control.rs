//! Kernel-WireGuard control-plane diff and convergence adapter (ADR 0029).
//!
//! Computes deterministic $O((\lvert P \rvert + \lvert O \rvert) \log (\lvert P \rvert + \lvert O \rvert))$
//! peer diffs using [`BTreeMap`] and drives a pluggable [`NetlinkControlTransport`]
//! without shelling out to `wg` or `wg-quick`.

use std::collections::BTreeMap;
use std::net::Ipv6Addr;
use std::sync::Mutex;

use nomos_core::mesh::address::{compile_addresses, format_ula_cidr};
use nomos_core::mesh::policy::{render_hosts_block, render_nftables_input};
use nomos_core::mesh::topology::{CompiledPeer, MeshCanon, compile_peer_set};
use nomos_mesh::{
    MIN_IPV6_PMTU, MeshControlPlane, MeshError, MeshResult, ObservedPeer, PeerDiff,
    tunnel_mtu_from_outer_pmtu,
};

const MAX_LINUX_IFNAME_LEN: usize = 15;

/// Validates a Linux network interface name (`1..=15` non-whitespace bytes).
fn validate_interface_name(interface: &str) -> MeshResult<()> {
    if interface.is_empty()
        || interface.len() > MAX_LINUX_IFNAME_LEN
        || interface.chars().any(char::is_whitespace)
    {
        return Err(MeshError::InvalidConfig(format!(
            "invalid WireGuard interface name `{interface}`"
        )));
    }
    Ok(())
}

/// Validates that a CIDR string lies within the configured `/48` ULA prefix `ula_prefix`.
fn validate_ula_cidr(cidr: &str, ula_prefix: [u8; 6]) -> MeshResult<()> {
    let (addr_str, prefix_str) = cidr.split_once('/').ok_or_else(|| {
        MeshError::InvalidConfig(format!("allowed IP `{cidr}` must be an IPv6 CIDR"))
    })?;
    let addr: Ipv6Addr = addr_str.parse().map_err(|_| {
        MeshError::InvalidConfig(format!("allowed IP `{cidr}` has invalid IPv6 address"))
    })?;
    let prefix_len: u8 = prefix_str.parse().map_err(|_| {
        MeshError::InvalidConfig(format!("allowed IP `{cidr}` has invalid prefix length"))
    })?;
    if !(48..=128).contains(&prefix_len) {
        return Err(MeshError::InvalidConfig(format!(
            "allowed IP `{cidr}` prefix length must be in 48..=128"
        )));
    }
    if addr.octets()[..6] != ula_prefix {
        let ula_cidr = format_ula_cidr(ula_prefix);
        return Err(MeshError::InvalidConfig(format!(
            "allowed IP `{cidr}` is outside required ULA prefix {ula_cidr}"
        )));
    }
    Ok(())
}

/// Validates that all desired peers carry non-empty `AllowedIPs` inside `ula_prefix`.
fn validate_compiled_peers(peers: &[CompiledPeer], ula_prefix: [u8; 6]) -> MeshResult<()> {
    for peer in peers {
        if peer.allowed_ips.is_empty() {
            return Err(MeshError::InvalidConfig(format!(
                "peer `{}` has empty allowed_ips",
                peer.node_id
            )));
        }
        for cidr in &peer.allowed_ips {
            validate_ula_cidr(cidr, ula_prefix)?;
        }
    }
    Ok(())
}

fn peer_needs_update(observed: &ObservedPeer, desired: &CompiledPeer) -> bool {
    observed.pubkey_digest != desired.pubkey_digest
        || observed.endpoint != desired.endpoint
        || observed.allowed_ips != desired.allowed_ips
        || observed.persistent_keepalive_secs != desired.persistent_keepalive_secs
}

/// Computes the deterministic peer diff between `observed` and `desired` peers.
///
/// Complexity: $O((\lvert P \rvert + \lvert O \rvert) \log (\lvert P \rvert + \lvert O \rvert))$
/// time and $O(\lvert P \rvert + \lvert O \rvert)$ auxiliary space using [`BTreeMap`].
#[must_use]
pub fn compute_peer_diff(observed: &[ObservedPeer], desired: &[CompiledPeer]) -> PeerDiff {
    let observed_map: BTreeMap<&str, &ObservedPeer> = observed
        .iter()
        .map(|peer| (peer.node_id.as_str(), peer))
        .collect();
    let desired_map: BTreeMap<&str, &CompiledPeer> = desired
        .iter()
        .map(|peer| (peer.node_id.as_str(), peer))
        .collect();

    let mut added = Vec::new();
    let mut updated = Vec::new();
    let mut removed = Vec::new();

    for (&node_id, &desired_peer) in &desired_map {
        match observed_map.get(node_id) {
            None => added.push(desired_peer.clone()),
            Some(&observed_peer) => {
                if peer_needs_update(observed_peer, desired_peer) {
                    updated.push(desired_peer.clone());
                }
            }
        }
    }

    for (&node_id, &observed_peer) in &observed_map {
        if !desired_map.contains_key(node_id) {
            removed.push(observed_peer.clone());
        }
    }

    PeerDiff {
        added,
        updated,
        removed,
    }
}

/// Pluggable OS/netlink transport for [`KernelWireGuardControl`].
///
/// Production implementations issue netlink (`genetlink` / `rtnetlink`) and
/// host-policy calls without shelling out to `wg` or `wg-quick`.
pub trait NetlinkControlTransport {
    /// Lists the currently configured peers on `interface`.
    fn list_peers(&self, interface: &str) -> MeshResult<Vec<ObservedPeer>>;

    /// Applies `diff` to `interface` in a single transport operation.
    fn apply_peer_diff(&self, interface: &str, diff: &PeerDiff) -> MeshResult<()>;

    /// Writes the managed `.nomos.internal` `/etc/hosts` block.
    fn write_hosts_block(&self, hosts_block: &str) -> MeshResult<()>;

    /// Applies the rendered `wg-nomos` `nftables` input policy.
    fn apply_nftables_policy(&self, policy: &str) -> MeshResult<()>;
}

#[derive(Debug, Default)]
struct InMemoryNetlinkState {
    interfaces: BTreeMap<String, BTreeMap<String, ObservedPeer>>,
    hosts_block: String,
    nftables_policy: String,
    applied_diffs: Vec<(String, PeerDiff)>,
}

/// Deterministic in-memory [`NetlinkControlTransport`] for lab and convergence tests.
#[derive(Debug, Default)]
pub struct InMemoryNetlinkTransport {
    state: Mutex<InMemoryNetlinkState>,
}

impl InMemoryNetlinkTransport {
    /// Creates an empty in-memory netlink transport.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a sorted snapshot of configured peers on `interface`.
    pub fn peers(&self, interface: &str) -> MeshResult<Vec<ObservedPeer>> {
        let guard = self
            .state
            .lock()
            .map_err(|_| MeshError::Transport("in-memory netlink state lock poisoned".into()))?;
        Ok(guard
            .interfaces
            .get(interface)
            .map(|peers| peers.values().cloned().collect())
            .unwrap_or_default())
    }

    /// Returns the latest managed `/etc/hosts` block applied through this transport.
    pub fn hosts_block(&self) -> MeshResult<String> {
        let guard = self
            .state
            .lock()
            .map_err(|_| MeshError::Transport("in-memory netlink state lock poisoned".into()))?;
        Ok(guard.hosts_block.clone())
    }

    /// Returns the latest `nftables` policy applied through this transport.
    pub fn nftables_policy(&self) -> MeshResult<String> {
        let guard = self
            .state
            .lock()
            .map_err(|_| MeshError::Transport("in-memory netlink state lock poisoned".into()))?;
        Ok(guard.nftables_policy.clone())
    }

    /// Returns the history of non-empty `(interface, PeerDiff)` updates applied.
    pub fn applied_diffs(&self) -> MeshResult<Vec<(String, PeerDiff)>> {
        let guard = self
            .state
            .lock()
            .map_err(|_| MeshError::Transport("in-memory netlink state lock poisoned".into()))?;
        Ok(guard.applied_diffs.clone())
    }
}

fn observed_from_compiled(peer: &CompiledPeer) -> ObservedPeer {
    ObservedPeer {
        node_id: peer.node_id.clone(),
        pubkey_digest: peer.pubkey_digest,
        endpoint: peer.endpoint.clone(),
        allowed_ips: peer.allowed_ips.clone(),
        persistent_keepalive_secs: peer.persistent_keepalive_secs,
    }
}

impl NetlinkControlTransport for InMemoryNetlinkTransport {
    fn list_peers(&self, interface: &str) -> MeshResult<Vec<ObservedPeer>> {
        self.peers(interface)
    }

    fn apply_peer_diff(&self, interface: &str, diff: &PeerDiff) -> MeshResult<()> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| MeshError::Transport("in-memory netlink state lock poisoned".into()))?;
        if diff.is_empty() {
            return Ok(());
        }
        let table = guard.interfaces.entry(interface.to_owned()).or_default();
        for removed in &diff.removed {
            table.remove(&removed.node_id);
        }
        for added in &diff.added {
            table.insert(added.node_id.clone(), observed_from_compiled(added));
        }
        for updated in &diff.updated {
            table.insert(updated.node_id.clone(), observed_from_compiled(updated));
        }
        guard
            .applied_diffs
            .push((interface.to_owned(), diff.clone()));
        Ok(())
    }

    fn write_hosts_block(&self, hosts_block: &str) -> MeshResult<()> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| MeshError::Transport("in-memory netlink state lock poisoned".into()))?;
        guard.hosts_block = hosts_block.to_owned();
        Ok(())
    }

    fn apply_nftables_policy(&self, policy: &str) -> MeshResult<()> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| MeshError::Transport("in-memory netlink state lock poisoned".into()))?;
        guard.nftables_policy = policy.to_owned();
        Ok(())
    }
}

/// Kernel-WireGuard [`MeshControlPlane`] adapter backed by [`NetlinkControlTransport`].
#[derive(Debug)]
pub struct KernelWireGuardControl<T: NetlinkControlTransport> {
    outer_pmtu: u16,
    tunnel_mtu: u16,
    transport: T,
}

impl<T: NetlinkControlTransport> KernelWireGuardControl<T> {
    /// Constructs a control-plane adapter, rejecting `outer_pmtu < MIN_IPV6_PMTU` (`1280`).
    pub fn new(outer_pmtu: u16, transport: T) -> MeshResult<Self> {
        let tunnel_mtu = tunnel_mtu_from_outer_pmtu(outer_pmtu)?;
        Ok(Self {
            outer_pmtu,
            tunnel_mtu,
            transport,
        })
    }

    /// Configured outer IPv6 PMTU (guaranteed `>= MIN_IPV6_PMTU`).
    #[must_use]
    pub const fn outer_pmtu(&self) -> u16 {
        self.outer_pmtu
    }

    /// Derived tunnel MTU (`outer_pmtu - 80`).
    #[must_use]
    pub const fn tunnel_mtu(&self) -> u16 {
        self.tunnel_mtu
    }

    /// Borrows the underlying [`NetlinkControlTransport`].
    #[must_use]
    pub const fn transport(&self) -> &T {
        &self.transport
    }
}

impl<T: NetlinkControlTransport> MeshControlPlane for KernelWireGuardControl<T> {
    fn observe_peers(&self, interface: &str) -> MeshResult<Vec<ObservedPeer>> {
        validate_interface_name(interface)?;
        self.transport.list_peers(interface)
    }

    fn apply_peer_set(
        &self,
        interface: &str,
        local_node_id: &str,
        canon: &MeshCanon,
    ) -> MeshResult<PeerDiff> {
        validate_interface_name(interface)?;
        if self.outer_pmtu < MIN_IPV6_PMTU {
            return Err(MeshError::InvalidConfig(format!(
                "outer_pmtu {} is below IPv6 minimum {MIN_IPV6_PMTU}",
                self.outer_pmtu
            )));
        }
        let desired = compile_peer_set(canon, local_node_id)
            .map_err(|err| MeshError::InvalidConfig(err.to_string()))?;
        validate_compiled_peers(&desired, canon.ula_prefix())?;

        let observed = self.transport.list_peers(interface)?;
        let diff = compute_peer_diff(&observed, &desired);
        if !diff.is_empty() {
            self.transport.apply_peer_diff(interface, &diff)?;
        }
        Ok(diff)
    }

    fn apply_hosts_block(&self, canon: &MeshCanon) -> MeshResult<()> {
        let _ =
            compile_addresses(canon).map_err(|err| MeshError::InvalidConfig(err.to_string()))?;
        let block = render_hosts_block(canon);
        self.transport.write_hosts_block(&block)
    }

    fn apply_nftables(&self, local_node_id: &str, canon: &MeshCanon) -> MeshResult<()> {
        let _ =
            compile_addresses(canon).map_err(|err| MeshError::InvalidConfig(err.to_string()))?;
        let policy = render_nftables_input(canon, local_node_id);
        self.transport.apply_nftables_policy(&policy)
    }
}
