# Slice 16: Mesh Control-Plane Port and Kernel-WireGuard Adapter

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/16-mesh-netlink-adapter`
- **Issue.** none

## Goal

Deliver the `MeshControlPlane` port contract in `nomos-mesh` and the kernel-WireGuard convergence adapter (`KernelWireGuardControl`) in `nomos-mesh-wireguard`, completing Milestone D8 and Experiment E4.
The adapter computes deterministic peer diffs in $O(\lvert P \rvert \log \lvert P \rvert)$ time, enforces `MIN_IPV6_PMTU = 1280` and `fd59:b69b:eb21::/48` prefix validation, and drives a pluggable `NetlinkControlTransport` with zero `wg` shell execution.
Experiment E4 verifies convergence, idempotency, peer revocation, hub failover/re-key, and fail-closed MTU rejection across a deterministic 4-node hub-and-spoke lab.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | | Untouched |
| Port | `crates/ports/nomos-mesh/src/lib.rs` | Add `MeshControlPlane`, `ObservedPeer`, and `PeerDiff` without `serde` |
| App | | Untouched |
| Adapter | `crates/adapters/nomos-mesh-wireguard/src/{control.rs,lib.rs,engine/mod.rs}` | Add `KernelWireGuardControl`, `NetlinkControlTransport`, `InMemoryNetlinkTransport`, `compute_peer_diff`, and deprecation note on legacy `engine` |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Pure ULA `fd59:b69b:eb21::/48` compilation and policy rendering | `crates/core/nomos-core/src/mesh/` | Consume `MeshCanon`, `CompiledPeer`, `compile_peer_set`, `render_hosts_block`, and `render_nftables_input` |
| Minimum IPv6 PMTU constant (`MIN_IPV6_PMTU = 1280`) and `MeshError` | `crates/ports/nomos-mesh/src/lib.rs` | Validate tunnel MTU and report port/adapter errors |
| 32-byte `Digest` | `crates/core/nomos-core/src/resource.rs` | Identify peer public-key digests in `ObservedPeer` and `PeerDiff` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| `MeshControlPlane` trait, `ObservedPeer`, and `PeerDiff` | `crates/ports/nomos-mesh/src/lib.rs` | Duplicate control-plane diff types or `serde` derives in `ports/` |
| Deterministic $O(\lvert P \rvert \log \lvert P \rvert)$ peer-diff computation and `KernelWireGuardControl` | `crates/adapters/nomos-mesh-wireguard/src/control.rs` | Shelling out to `wg` or `wg-quick`, or duplicating ULA derivation outside `nomos-core::mesh` |

## Oracle

- `crates/adapters/nomos-mesh-wireguard/tests/mesh_control_plane.rs` (Experiment E4, `Trust-Boundary: verifier`):
  - Initial 4-node hub-and-spoke convergence (`hub-gcp`, `fedora-blade`, `g15-01`, `spot-worker-1`) installs exact `fd59:b69b:eb21::/48` peers, `.nomos.internal` `/etc/hosts` block, and default-drop `wg-nomos` `nftables` policy.
  - Re-applying identical `MeshCanon` produces an empty `PeerDiff` (`added`, `updated`, and `removed` all empty).
  - Revoking `spot-worker-1` removes it from `hub-gcp`'s peer set and drops it from both `/etc/hosts` and `nftables` rules.
  - Hub failover and key rotation update endpoints and public-key digests deterministically across all edge nodes.
  - Configuring `outer_pmtu < 1280` fails closed with `MeshError::InvalidConfig`.

## Complexity

Let $\lvert P \rvert$ be the number of peers in `MeshCanon`, $\lvert O \rvert$ be the number of observed peers, and $b$ be the byte length of rendered `/etc/hosts` or `nftables` policy text.

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `control::compute_peer_diff` | $O((\lvert P \rvert + \lvert O \rvert) \log (\lvert P \rvert + \lvert O \rvert))$ | $O(\lvert P \rvert + \lvert O \rvert)$ | No | Proof (`BTreeMap` index over desired/observed peers and linear merge) |
| `MeshControlPlane::observe_peers` | One transport call + $O(\lvert O \rvert)$ | $O(\lvert O \rvert)$ | No | Port cost contract |
| `MeshControlPlane::apply_peer_set` | One transport call + $O(\lvert P \rvert \log \lvert P \rvert)$ | $O(\lvert P \rvert)$ | No | Port cost contract |
| `MeshControlPlane::apply_hosts_block` | One transport call + $O(b)$ | $O(b)$ | No | Port cost contract |
| `MeshControlPlane::apply_nftables` | One transport call + $O(b)$ | $O(b)$ | No | Port cost contract |

## ADRs and Trust-Boundary Commits

- [ADR 0029](../../adr/0029-kernel-wireguard-ipv6-mesh.md): Kernel WireGuard IPv6 Mesh on RFC 4193 ULA.
- `Trust-Boundary: verifier`: `crates/adapters/nomos-mesh-wireguard/tests/mesh_control_plane.rs`.

## Deletes

- None in this slice; adds a deprecation notice to `crates/adapters/nomos-mesh-wireguard/src/engine/mod.rs` noting that the custom BLAKE3-Noise engine is superseded by [ADR 0029](../../adr/0029-kernel-wireguard-ipv6-mesh.md) and scheduled for deletion once `nomos-loom` migrates in Slice 17.

## Depends On

- `stack/v0.3.0-alpha.1/15-mesh-core-ula` (`nomos-core::mesh`).

## Unchecked

- Live Linux `rtnetlink` / `genetlink` kernel socket transport implementation (deferred to live host integration; Slice 16 exercises `InMemoryNetlinkTransport`).
