# Slice 15: Pure Mesh Control-Plane Domain (`nomos-core::mesh`)

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/15-mesh-core-ula`
- **Issue.** none

## Goal

Deliver the pure `#![no_std]` + `alloc` mesh control-plane domain (`nomos-core::mesh`).
It implements deterministic Request for Comments (RFC) 4193 Unique Local Address (ULA) IPv6 derivation on `fd4e:6f6d:6f73::/48` and compile-time address collision rejection.
It also compiles hub-and-spoke WireGuard peer sets with revocation filtering, drives leased on-demand IPv4 bridge transitions with `ClockStamp` and `offload::budget`, and renders deterministic `nftables` input rules and `/etc/hosts` blocks.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-core/src/mesh/{mod.rs,address.rs,topology.rs,policy.rs}`, `crates/core/nomos-core/src/lib.rs`, `crates/core/nomos-core/tests/mesh_ula_oracle.rs` | Add `mesh` module and ULA verification oracle |
| Port | | Untouched |
| App | | Untouched |
| Adapter | | Untouched |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| 32-byte cryptographic `Digest` | `crates/core/nomos-core/src/resource.rs` | Public-key digest input to ULA Interface Identifier (IID) derivation |
| Suspend- and reboot-aware `ClockStamp` | `crates/core/nomos-core/src/time.rs` | `is_expired_at` lease expiration for `Ipv4BridgeState` |
| K4 micro-USD budget gate | `crates/core/nomos-core/src/offload/budget.rs` | `evaluate_admission` for on-demand IPv4 bridge activation |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| ULA `fd4e:6f6d:6f73::/48` address derivation and collision detection | `crates/core/nomos-core/src/mesh/address.rs` | Duplicate ULA prefix constants or IID bit-packing in `ports/`, `app/`, or `adapters/` |
| Hub-and-spoke peer-set compilation and IPv4 bridge state machine | `crates/core/nomos-core/src/mesh/topology.rs` | Duplicate `AllowedIPs` role rules, keepalive policy, or bridge lease expiration in `app/` or `adapters/` |
| Deterministic `nftables` input chain and `/etc/hosts` block rendering | `crates/core/nomos-core/src/mesh/policy.rs` | Duplicate firewall rule templates or `.nomos.internal` formatting in `adapters/` |

## Oracle

- `crates/core/nomos-core/tests/mesh_ula_oracle.rs`:
  - Deterministic ULA derivation inside `fd4e:6f6d:6f73::/48` and canonical IPv6 formatting (specification oracle from [ADR 0029](../../adr/0029-kernel-wireguard-ipv6-mesh.md)).
  - Compile-time rejection of synthetic IID collision (`MeshDomainError::AddressCollision`).
  - Peer-set symmetry between `Hub` (`/128`) and `Edge`/`Ephemeral` (`fd4e:6f6d:6f73::/48`, `persistent_keepalive_secs = Some(25)`), plus exclusion of revoked nodes.
  - Deterministic `nftables` and `/etc/hosts` rendering across permuted insertion orders.
  - `Ipv4BridgeState` expiration across `CLOCK_BOOTTIME` suspend and `boot_id_hash` reboot.

## Complexity

Let $|P|$ be the number of peers in `MeshCanon` and $|F|$ be the number of declared firewall flows.

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `address::derive_node_ipv6`, `address::format_ipv6` | $O(1)$ | $O(1)$ | Yes | Proof (fixed 16-byte array and 8-hextet formatting) |
| `address::compile_addresses` | $O(\lvert P \rvert \log \lvert P \rvert)$ | $O(\lvert P \rvert)$ | Yes | Proof (sort by node ID and adjacent/sorted IPv6 collision scan) |
| `topology::compile_peer_set` | $O(\lvert P \rvert \log \lvert P \rvert)$ | $O(\lvert P \rvert)$ | Yes | Proof (sort by node ID and single pass over non-revoked peers) |
| `topology::step_ipv4_bridge` | $O(1)$ | $O(1)$ | No | Proof (constant `ClockStamp::is_expired_at` and `evaluate_admission` calls) |
| `policy::render_nftables_input` | $O(\lvert P \rvert + \lvert F \rvert)$ | $O(\lvert P \rvert + \lvert F \rvert)$ | No | Proof (linear pass over canonicalized nodes and flows) |
| `policy::render_hosts_block` | $O(\lvert P \rvert)$ | $O(\lvert P \rvert)$ | No | Proof (linear pass over canonicalized non-revoked nodes) |

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: specification`: `docs/adr/0029-kernel-wireguard-ipv6-mesh.md`.
- `Trust-Boundary: verifier`: `crates/core/nomos-core/tests/mesh_ula_oracle.rs`.

## Deletes

- None in this slice; `nomos-mesh-wireguard` retirement is tracked at the port and adapter layers in subsequent slices.

## Depends On

- `stack/v0.3.0-alpha.1/03-clock-stamp-boottime` (`nomos-core::time::ClockStamp`).
- `stack/v0.3.0-alpha.1/08-offload-core-and-e1` (`nomos-core::offload::budget`).

## Unchecked

- Netlink WireGuard adapter, `nftables` Substrate adapter, `/etc/hosts` file reconciliation, and GCP `e2-micro` hub provisioning (deferred to subsequent slices).
