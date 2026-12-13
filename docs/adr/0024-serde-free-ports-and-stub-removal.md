# ADR 0024: Serde-Free Ports, Typed Cloud Drift, and Stub Adapter Removal

- **Status.** Accepted. The project owner made this decision on 2026-12-12.
- **Date.** 2026-12-12
- **Supersedes.** [ADR 0001](0001-headscale-mesh-adapter.md) (Headscale preliminary mesh adapter).
- **Amends.** [ADR 0002](0002-vault-cipher-adapter.md) (retires the `nomos-cipher-vault` stub crate; `nomos-cipher-age-vtpm` owns the cipher vault implementation).

## Context

The hexagonal layout rule ([ADR 0000](0000-foundations.md)) states that driven ports under `crates/ports/` carry domain types only and that wire formats live inside `crates/adapters/`.
Four port crates (`nomos-cipher`, `nomos-cloud`, `nomos-mesh`, and `nomos-protocol`) accumulated `serde` dependencies and `#[derive(Serialize, Deserialize)]` attributes on port types, coupling domain contracts to wire encoding choices.
`nomos-cloud` also depended on `blake3`, used `std::net::Ipv6Addr` instead of `core::net::Ipv6Addr`, and represented resource drift kind as an untyped `String` (`CloudDriftItem.kind`).
Meanwhile, the `ControlHandler` trait lived in the QUIC adapter (`nomos-protocol-quic`) rather than the `nomos-protocol` port, and two preliminary stub crates (`nomos-cipher-vault` and `nomos-mesh-headscale`) remained in the workspace after `nomos-cipher-age-vtpm` and `nomos-mesh-wireguard` replaced them.

## Decision

1. **Ports carry domain types without `serde`.** `crates/ports/` crates must not depend on `serde` as a normal dependency. Wire serialization and deserialization DTOs (`wire` modules with explicit `From` or `TryFrom` conversions) live privately inside the adapters and binaries (`nomos-cipher-age-vtpm`, `nomos-cloud-gcp`, `nomos-mesh-wireguard`, `nomos-protocol-quic`, and `nomos-loom`). `cargo xtask check-layers` enforces this with `FORBIDDEN [port-depends-on-serde]`.
2. **Typed `CloudDriftKind` and `core::net::Ipv6Addr` in `nomos-cloud`.** `CloudDriftItem.kind` is a typed domain enum (`CloudDriftKind::{Subnetwork, Firewall, Instance}`) instead of a `String`. `nomos-cloud` drops `blake3` and `serde`, uses `nomos_canon::sha256::Sha256` for `TopologySpec::spec_digest`, and uses `core::net::Ipv6Addr` in `validation.rs`.
3. **`ControlHandler` moves to `nomos-protocol`.** The async `ControlHandler` trait moves from `nomos-protocol-quic` into `crates/ports/nomos-protocol`, with a re-export in `nomos-protocol-quic` for adapter callers.
4. **Stub adapter crates are removed.** `crates/adapters/nomos-cipher-vault` and `crates/adapters/nomos-mesh-headscale` are deleted from the workspace, along with their unused dependencies in `nomos-cell` and `nomos-loom` and their discarded stub calls in `nomos-loom`. [ADR 0001](0001-headscale-mesh-adapter.md) is superseded by [ADR 0019](0019-wireguard-mesh-and-quic-protocol.md), and [ADR 0002](0002-vault-cipher-adapter.md) is amended so [ADR 0018](0018-age-vtpm-cipher-adapter.md) stands as the active cipher adapter decision.

## Consequences

- Adapters and binaries own their wire schemas and JSON/CBOR representations independently of port domain types.
- `cargo xtask check-layers` rejects any future normal dependency on `serde` in `crates/core/` or `crates/ports/`.
- The workspace shrinks from 22 crates to 20 crates with no unimplemented stub adapters remaining.
