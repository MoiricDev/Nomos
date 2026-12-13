# ADR 0029: Kernel WireGuard IPv6 Mesh on RFC 4193 ULA

- **Status.** Accepted
- **Date.** 2026-12-12
- **Supersedes.** [ADR 0001](0001-headscale-mesh-adapter.md), [ADR 0019](0019-wireguard-mesh-and-quic-protocol.md) §1

## Context

Nomos needs an encrypted control-plane overlay between Loom, persistent Cell hosts, and ephemeral cloud workers across Network Address Translation (NAT) boundaries and dual-stack networks.
Earlier decisions placed coordination in an external Headscale server ([ADR 0001](0001-headscale-mesh-adapter.md)) and then in a custom userspace WireGuard tunnel engine (`nomos-mesh-wireguard`, [ADR 0019](0019-wireguard-mesh-and-quic-protocol.md) §1).

Both approaches carry unnecessary operational and maintenance cost.
An external Headscale server introduces a separate control database and identity lifecycle outside Canon.
A userspace WireGuard engine duplicates kernel cryptography, replay protection, timer wheels, and Generic Segmentation Offload (GSO) framing that the Linux kernel `wireguard` module already implements and maintains.
Meanwhile, [ADR 0019](0019-wireguard-mesh-and-quic-protocol.md) §2 (`nomos-protocol` and `nomos-protocol-quic`) remains in force for authenticated Loom-to-Cell remote procedure calls (RPC) over Internet Protocol version 6 (IPv6).

## Decision

### 1. Retire the Userspace WireGuard Engine in Favor of Kernel WireGuard

Nomos retires the custom userspace BLAKE3-Noise and `nomos-mesh-wireguard` dataplane design from [ADR 0019](0019-wireguard-mesh-and-quic-protocol.md) §1 and the Headscale coordination dependency from [ADR 0001](0001-headscale-mesh-adapter.md).
The Nomos control plane (`nomos-core::mesh`) compiles desired mesh topology, addressing, and firewall policy directly from Canon.
Linux Substrate adapters apply the compiled peer set to the in-kernel `wireguard` interface `wg-nomos` over netlink without shelling out to `wg` or `wg-quick`.

### 2. Deterministic RFC 4193 ULA Addressing

All mesh nodes address one another over IPv6 inside a Request for Comments (RFC) 4193 Unique Local Address (ULA) `/48` prefix (`MESH_ULA_PREFIX`, defaulting to `fd4e:6f6d:6f73::/48`, and overridable per fleet via `MeshCanon::with_ula_prefix`).
`MeshCanon::with_ula_prefix` rejects any 48-bit prefix whose first octet is not `0xfd` (`MeshDomainError::InvalidUlaPrefix`).
Each node's 128-bit address is derived deterministically from its 16-bit `site_id` and its 32-byte public-key `Digest` via `derive_node_ipv6_in`:

- Bytes `[0..6]`: the `/48` ULA prefix from `MeshCanon::ula_prefix` (`fd4e:6f6d:6f73` by default).
- Bytes `[6..8]`: `site_id.to_be_bytes()`.
- Bytes `[8..16]`: `pubkey_digest.as_bytes()[0..8]` as the 64-bit Interface Identifier (IID).

Address compilation sorts nodes by identifier and rejects any duplicate 128-bit IPv6 collision at compile time (`MeshDomainError::AddressCollision`).

### 3. Hub-and-Spoke Topology with Always Free GCP Hub and Leased IPv4 Bridge

Nodes take one of three roles: `Hub`, `Edge`, or `Ephemeral`.
The baseline deployment uses one Always Free Google Cloud Platform (GCP) `e2-micro` instance as the `Hub` node.

- `Hub` nodes peer with every non-revoked node using `/128` `AllowedIPs` entries and forward mesh traffic between `Edge` and `Ephemeral` peers.
- `Edge` and `Ephemeral` nodes peer with `Hub` nodes using `fd4e:6f6d:6f73::/48` in `AllowedIPs` and `persistent_keepalive_secs = Some(25)` to hold NAT mappings open.
- Revoked nodes are excluded from every compiled peer set.

When an IPv4-only endpoint or legacy upstream requires Internet Protocol version 4 (IPv4) reachability, the hub or bridge node activates a leased on-demand IPv4 bridge (`Ipv4BridgeState::Active`).
Activation is gated by `nomos-core::offload::budget::evaluate_admission` so bridge spend shares the same micro-USD ceiling as Spot offload jobs, and expiration is evaluated against `ClockStamp::is_expired_at` so lid-closed `CLOCK_BOOTTIME` suspends and host reboots (`boot_id_hash` changes) expire stale bridge leases deterministically.

### 4. Host-Local Policy and Name Resolution

`nomos-core::mesh::policy` renders two deterministic host artifacts from Canon:

- An `nftables` input chain for `wg-nomos` with default-drop policy, allowing established/related return traffic, ICMPv6 neighbor/diagnostic traffic, and only the `(protocol, port)` flows declared in Canon.
- A managed `/etc/hosts` block mapping each non-revoked node to `<node>.nomos.internal` at its derived ULA address, sorted by node identifier.

## Consequences

- Mesh encryption, key rotation, anti-replay, and packet framing stay inside the Linux kernel `wireguard` module.
- Topology, peer authorization, and revocation remain deterministic, pure `#![no_std]` computations in `nomos-core::mesh`.
- `nomos-protocol-quic` ([ADR 0019](0019-wireguard-mesh-and-quic-protocol.md) §2) runs unchanged over `wg-nomos` ULA addresses.
- Port, netlink adapter, `nftables` adapter, and `/etc/hosts` wiring are deferred to subsequent slices.
