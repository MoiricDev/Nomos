# Slice 07: Pure Retry/ID and Single-RPC Cloud v2

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/07-single-rpc-cloud-v2`
- **Issue.** none

## Goal

Deliver pure `#![no_std]` deterministic exponential backoff (`nomos-core::retry`, K5), pure non-zero 16-byte request IDs (`nomos-core::id`, K6), single-RPC non-blocking `nomos-cloud` Spot instance and operation primitives (`SpotWorkerSpec`, `ScopedCloudResource`, `create_spot_instance`, `delete_spot_instance`, `poll_operation_once`, `list_scoped_resources`), and pure IPv6 REST implementation plus `rest.rs` decomposition in `nomos-cloud-gcp`.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-core/src/{retry.rs,id.rs,lib.rs}` | Add K5 `retry` and K6 `id` modules with unit tests |
| Port | `crates/ports/nomos-cloud/src/{lib.rs,spec.rs}` | Add `SpotWorkerSpec`, `ScopedCloudResource`, `CloudOperationStatus`, and single-RPC methods on `CloudSubstrate` |
| App | | Untouched |
| Adapter | `crates/adapters/nomos-cloud-gcp/src/{lro.rs,rest.rs,rest_types.rs,auth.rs,lib.rs}` and `tests/mock_gcp_rest.rs` | Use `nomos_core::id::request_id`, implement single-RPC Spot REST methods, and decompose `apply_topology_with_epoch` |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Content digest (`Digest`) | `crates/core/nomos-core/src/resource.rs` | Input seed for `retry` jitter and `id::request_id` |
| GCP URL origin pinning (`build_gcp_url`, `resolve_lro_poll_url`) | `crates/adapters/nomos-cloud-gcp/src/url_guard.rs` | Build Spot instance, operation, and list URLs safely |
| GCP token caching (`GcpTokenProvider`) | `crates/adapters/nomos-cloud-gcp/src/auth.rs` | Acquire cached OAuth2 bearer token for single-RPC calls |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| K5 deterministic exponential backoff policy (`RetryPolicy`) | `crates/core/nomos-core/src/retry.rs` | Duplicate backoff formulas in `ports/` or `adapters/` |
| K6 deterministic non-zero 16-byte request ID (`request_id`, `format_uuid_like`) | `crates/core/nomos-core/src/id.rs` | Ad-hoc UUIDv5 formatting in `nomos-cloud-gcp/src/lro.rs` |
| Single-RPC Spot instance and LRO port contract | `crates/ports/nomos-cloud/src/{lib.rs,spec.rs}` | Hidden sleep/poll loops behind single-RPC port methods |

## Oracle

- `crates/core/nomos-core/src/retry.rs` unit tests: regression tests for exponential cap, zero-attempt floor, max-attempts bound, and deterministic `Digest`-seeded jitter.
- `crates/core/nomos-core/src/id.rs` unit tests: regression tests for non-zero 16-byte invariant, RFC 4122 bit layout, determinism, and `format_uuid_like` formatting.
- `crates/adapters/nomos-cloud-gcp/tests/mock_gcp_rest.rs`: `[::1]` mock-server integration test verifying single-RPC `create_spot_instance` (`IPV6_ONLY`, `SPOT`, `DELETE`, non-zero `?requestId=`, absence of IPv4 `accessConfigs`), `poll_operation_once`, `list_scoped_resources`, and `delete_spot_instance`.

## Complexity

Let $|R|$ be the number of resources returned by `list_scoped_resources` and $|T|$ be the number of tags on a `SpotWorkerSpec`.

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `nomos_core::retry::RetryPolicy::delay_ms` | $O(1)$ | $O(1)$ | No | Proof (shift clamped to `u32`, integer arithmetic) |
| `nomos_core::id::request_id`, `format_uuid_like` | $O(1)$ | $O(1)$ | No | Proof (fixed 16-byte slice copy and 36-char format) |
| `GcpCloudAdapter::create_spot_instance` | $O(\lvert T \rvert)$ | $O(\lvert T \rvert)$ | No | Proof (one HTTP POST, serializes tags) |
| `GcpCloudAdapter::delete_spot_instance` | $O(1)$ | $O(1)$ | No | Proof (one HTTP DELETE) |
| `GcpCloudAdapter::poll_operation_once` | $O(1)$ | $O(1)$ | No | Proof (one HTTP GET) |
| `GcpCloudAdapter::list_scoped_resources` | $O(\lvert R \rvert)$ | $O(\lvert R \rvert)$ | No | Proof (one HTTP GET, maps $|R|$ items) |

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: specification`: `docs/adr/0025-single-rpc-cloud-port.md`.
- `Trust-Boundary: verifier`: `crates/adapters/nomos-cloud-gcp/tests/mock_gcp_rest.rs` (Spot single-RPC integration test).

## Deletes

- Replaces ad-hoc `deterministic_request_id` BLAKE3 UUIDv5 builder in `crates/adapters/nomos-cloud-gcp/src/lro.rs` with `nomos_core::id::request_id`.

## Depends On

- `stack/v0.3.0-alpha.1/06-serde-free-ports-and-stub-prune` (`nomos-cloud` serde-free port baseline).

## Unchecked

- Application-layer orchestration driving `poll_operation_once` and `RetryPolicy` for Spot offload workers (deferred to subsequent offload app/bin slices).
