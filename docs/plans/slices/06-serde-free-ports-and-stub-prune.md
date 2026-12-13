# Slice 06: Serde-Free Ports and Stub Adapter Prune

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/06-serde-free-ports-and-stub-prune`
- **Issue.** none

## Goal

Remove `serde` from `nomos-cipher`, `nomos-cloud`, `nomos-mesh`, and `nomos-protocol` so port crates carry domain types only, convert `CloudDriftItem.kind` from `String` to a typed `CloudDriftKind` enum, move `ControlHandler` into `nomos-protocol`, isolate wire serialization DTOs inside adapters and `nomos-loom`, enforce `FORBIDDEN [port-depends-on-serde]` in `nomos-xtask`, and delete the unused `nomos-cipher-vault` and `nomos-mesh-headscale` stub crates.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | | Untouched |
| Port | `crates/ports/{nomos-cipher,nomos-cloud,nomos-mesh,nomos-protocol}` | Remove `serde` and `blake3` dependencies, remove `Serialize`/`Deserialize` derives, use `core::net::Ipv6Addr`, add `CloudDriftKind`, and define `ControlHandler` in `nomos-protocol` |
| App | | Untouched |
| Adapter | `crates/adapters/{nomos-cipher-age-vtpm,nomos-cloud-gcp,nomos-mesh-wireguard,nomos-protocol-quic}` | Add private `wire` serde DTOs with `From`/`TryFrom` conversions, adopt `CloudDriftKind`, re-export `ControlHandler`, and delete `nomos-cipher-vault` and `nomos-mesh-headscale` |
| Bin | `crates/bin/{nomos-cell,nomos-loom}` | Add private `wire` DTOs for HTTP/JSON responses in `nomos-loom` and remove unused stub dependencies and calls |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Pure-Rust SHA-256 digest | `crates/core/nomos-canon/src/sha256.rs` | Deterministic `TopologySpec::spec_digest` without `blake3` in `nomos-cloud` |
| Layer dependency checker | `crates/bin/nomos-xtask/src/layers.rs` | Enforce `FORBIDDEN [port-depends-on-serde]` across `core/` and `ports/` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| `ControlHandler` trait | `crates/ports/nomos-protocol/src/lib.rs` | Redefining `ControlHandler` in adapter crates |
| `CloudDriftKind` enum | `crates/ports/nomos-cloud/src/spec.rs` | Untyped string drift kinds in `CloudDriftItem` |
| Private adapter/bin wire DTOs | `crates/adapters/*/src/wire.rs`, `crates/bin/nomos-loom/src/wire.rs` | `serde` derives on port domain types |

## Oracle

- `cargo xtask check-layers` (`FORBIDDEN [port-depends-on-serde]` unit test and 20-package workspace check).
- `cargo xtask check-core-purity` and `cargo xtask check-trust-boundary --base 771661fd`.
- Existing adapter and binary integration suites under `crates/*/*/tests/` (regression and contract tests).

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `TopologySpec::spec_digest` | $O(N)$ in total bytes of fields | $O(1)$ | No | Inspection (single-pass SHA-256) |
| Wire DTO `From`/`TryFrom` | $O(N)$ in fields/items | $O(N)$ | No | Inspection (linear field copy) |

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: specification`: [ADR 0024](../../adr/0024-serde-free-ports-and-stub-removal.md) and `docs/adr/README.md`.
- `Trust-Boundary: verifier`: root `Cargo.toml`, `Cargo.lock`, `crates/bin/nomos-xtask/src/layers.rs`, and `crates/*/*/tests/`.

## Deletes

- `crates/adapters/nomos-cipher-vault/` and `crates/adapters/nomos-mesh-headscale/`.
- Unused stub dependencies in `crates/bin/nomos-cell/Cargo.toml` and `crates/bin/nomos-loom/Cargo.toml` and discarded stub calls in `crates/bin/nomos-loom/src/main.rs`.

## Depends On

- Slice 05 (`stack/v0.3.0-alpha.1/05-warp-and-snapshot-perf`).

## Unchecked

- No live GCP or hardware TPM2 execution in local workspace tests; GCP REST and vTPM posture remain verified against mock HTTP and local software fixtures.
