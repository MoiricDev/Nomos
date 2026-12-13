# ADR 0025: Single-RPC Cloud Port, Pure Retry Policy, and Deterministic Request IDs

- **Status.** Accepted. The project owner made this decision on 2026-12-13.
- **Date.** 2026-12-13
- **Amends.** [ADR 0021](0021-cloud-substrate-port-and-gcp-adapter.md) (Cloud Substrate Port and GCP Adapter).

## Context

[ADR 0021](0021-cloud-substrate-port-and-gcp-adapter.md) introduced `nomos-cloud` and `nomos-cloud-gcp` with multi-step methods (`apply_topology`, `submit_spot_batch`, `delete_batch_job`) that embed polling loops and `tokio::time::sleep` calls inside the adapter.
Inside `nomos-cloud-gcp`, `lro.rs` also computed retry backoff delays and deterministic request IDs (`deterministic_request_id` via `blake3`) locally, while `apply_topology_with_epoch` combined subnet, firewall, and instance mutation branches into a single 189-line function.

Hiding retry and poll loops behind a port method violates the single-I/O-operation port cost contract: callers in `nomos-app` cannot bound RPC counts, persist state between polls across crashes, or apply pure backoff policy.
Offload Spot worker management also requires direct single-RPC primitives for creating ephemeral IPv6-only Spot VMs (`SPOT`, `maxRunDuration`, `DELETE` termination action, zero IPv4 `accessConfigs`), deleting instances, polling an operation once, and listing scoped resources for reconciliation and cleanup.

## Decision

1. **Pure deterministic retry policy (`nomos-core::retry`).**
   `crates/core/nomos-core/src/retry.rs` defines a `#![no_std]`, panic-free `RetryPolicy` and deterministic jittered exponential backoff calculation seeded by a `nomos_core::resource::Digest` (`delay_ms` / `next_delay`).
   Retry and backoff policy belong in `nomos-core`; adapters do not own independent backoff formulas.

2. **Pure non-zero 16-byte request IDs (`nomos-core::id`).**
   `crates/core/nomos-core/src/id.rs` defines `request_id(seed: Digest) -> [u8; 16]` and `format_uuid_like(bytes: [u8; 16]) -> String`.
   `request_id` derives 16 bytes from `seed`, sets the RFC 4122 version/variant bit layout (`(b[6] & 0x0f) | 0x50` and `(b[8] & 0x3f) | 0x80`), and guarantees the 16-byte value is never all-zeros.
   This is explicitly a truncated digest-derived RFC-4122-formatted identifier, not a SHA-1 UUIDv5.
   `nomos-cloud-gcp` uses `nomos_core::id::request_id` for `?requestId=` query parameters instead of ad-hoc local UUIDv5 formatting.

3. **Single-RPC non-blocking `nomos-cloud` port methods.**
   `CloudSubstrate` adds four single-RPC methods without `serde` dependencies:
   - `create_spot_instance`: issues one `POST .../instances?requestId=<id>` call for a `SpotWorkerSpec` and returns an operation handle without polling or sleeping.
   - `delete_spot_instance`: issues one `DELETE .../instances/<name>?requestId=<id>` call and returns an operation handle without polling or sleeping.
   - `poll_operation_once`: issues one `GET` on an operation URL and returns its current status without sleeping or looping.
   - `list_scoped_resources`: issues one `GET` list call for instances in a project and zone and returns `Vec<ScopedCloudResource>`.
   Each method performs at most one cloud RPC per call; retry and polling loops are driven by the caller.
   Existing `CloudSubstrate` methods (`auth_posture`, `plan_topology`, `apply_topology`, `submit_spot_batch`, `delete_batch_job`) remain intact so existing callers and `[::1]` mock tests continue to pass.

4. **Spot IPv6-only REST and adapter cleanup in `nomos-cloud-gcp`.**
   `nomos-cloud-gcp` implements the four single-RPC methods over pure IPv6 REST without `gcloud` subprocesses or hidden sleep loops:
   - `scheduling.provisioningModel = "SPOT"`, `maxRunDuration`, and `instanceTerminationAction = "DELETE"`.
   - `networkInterfaces[0].stackType = "IPV6_ONLY"`, no IPv4 `accessConfigs`, and optional `ipv6AccessConfigs` Standard Tier (`networkTier = "STANDARD"`, `type = "DIRECT_IPV6"`).
   - `apply_topology_with_epoch` in `rest.rs` is decomposed into small per-resource helper functions.

## Consequences

- `nomos-core` remains `#![no_std]` and `PURITY.toml`-compliant with zero new external dependencies.
- `nomos-cloud` remains `serde`-free and explicitly documents the one-RPC cost contract on each new port method.
- `nomos-cloud-gcp` uses `nomos_core::id::request_id` for idempotent `?requestId=` parameters and exposes non-blocking Spot instance lifecycle primitives for `nomos-app`.
