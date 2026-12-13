//! Kernel-WireGuard control-plane adapter for [`nomos_mesh`] ([ADR 0029](../../../docs/adr/0029-kernel-wireguard-ipv6-mesh.md)).
//!
//! Computes deterministic $O((\lvert P \rvert + \lvert O \rvert) \log (\lvert P \rvert + \lvert O \rvert))$
//! peer diffs and drives a pluggable [`NetlinkControlTransport`] without shelling out
//! to `wg` or `wg-quick`.

pub mod control;

pub use control::{
    InMemoryNetlinkTransport, KernelWireGuardControl, NetlinkControlTransport, compute_peer_diff,
};
