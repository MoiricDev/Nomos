# Slice 22: NAR Worker and Leased Cache Proxy

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/22-nar-worker-and-leased-cache-proxy`
- **Issue.** none

## Goal

Deliver in-tree `nix-archive-1` (`NAR`) serialization, `ring` Ed25519 `.narinfo` signing, preemption-safe binary-cache publication over `nomos-cloud::ObjectStore`, a bounded `[::1]:7441` HTTP cache proxy in `nomos-cell`, read-only cache lease issuance in `nomos-loom`, and `nomos-ctl burst build-closure` admission planning without adding external Cargo dependencies.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-core/src/offload/{mod.rs,nar.rs}` | Add `NarCompression`, `NarInfoRecord`, `CacheInfoRecord`, `CacheTokenScope`, `MAX_PROXY_OBJECT_BYTES`, and `encode_nixbase32_sha256` |
| Port | — | Untouched (reuses `nomos_cloud::ObjectStore` and `nomos_store::LeaseStore`) |
| App | `crates/app/nomos-app/src/offload.rs` | Add `CacheProxyService` and `publish_signed_closure_entry` over `ObjectStore` |
| Adapter | — | Untouched |
| Bin | `crates/bin/{nomos-offload-worker,nomos-cell,nomos-loom,nomos-ctl}/src/` | Add `nar` and `sign` in worker, `cache_proxy` in cell, `POST /v1/leases/gcs-cache` in loom, and `burst build-closure` in ctl |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| `StorePathBasename`, `NarInfoFingerprint` | `nomos-core::nix` | Store path validation and canonical fingerprint construction |
| `TmpfsKeyGuard`, `WorkerEnvSpec` | `nomos-offload-worker`, `nomos-core::offload::staging` | Ephemeral `0400` tmpfs signing key guard and upload phase rules |
| `ObjectStore` | `nomos-cloud::object_store` | Single-RPC binary-cache reads and atomic publication |
| `LeaseBroker`, `ClockStamp` | `nomos-loom::lease`, `nomos-core::time` | Short-lived read-only cache lease issuance (`TTL <= 900s`) |
| `plan_and_admit_launch` | `nomos-app::offload` | Budget admission for `nomos-ctl burst build-closure` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| `nar-records-and-nixbase32` | `crates/core/nomos-core/src/offload/nar.rs` | Duplicate `NarInfoRecord`, `CacheInfoRecord`, or `encode_nixbase32_sha256` implementations |
| `cache-proxy-service` | `crates/app/nomos-app/src/offload.rs` | Direct `ObjectStore` proxy logic in `nomos-cell` or `nomos-loom` |
| `nar-serializer-and-signer` | `crates/bin/nomos-offload-worker/src/{nar.rs,sign.rs}` | External `nix-compat` or shell `nix-store --dump` in worker runtime |

## Oracle

- `crates/bin/nomos-offload-worker/tests/nar_nix_oracle.rs` (`Trust-Boundary: verifier`):
  - Serializes a temporary directory containing regular files (varying lengths modulo 8), an executable file, a symlink, and nested subdirectories via `dump_path_to_nar`, asserting byte-for-byte parity and `nix-hash --type sha256 --base32` parity against live `nix-store --dump`, plus `ring` Ed25519 `.narinfo` signature verification.
- `crates/bin/nomos-cell/tests/cache_proxy_smoke.rs` (`Trust-Boundary: verifier`):
  - Binds `cache_proxy` on `[::1]:0` with an in-memory `ObjectStore`, verifying `/nix-cache-info`, `/<hash>.narinfo`, `/nar/<file>.nar`, rejection of invalid hashes and traversal (`400`/`404`), and rejection of payloads exceeding `max_bytes`.

## Complexity

Let $B$ be the total uncompressed NAR byte length of a store path, $E$ be the number of directory entries in the tree, $N$ be the byte length of a `.narinfo` or object path, and $R$ be the number of references in a `NarInfoRecord`.

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `encode_nixbase32_sha256` | $O(1)$ (fixed 32B digest) | $O(1)$ (`[u8; 52]`) | No | Fixed-iteration bit-packing over `[u8; 52]` output |
| `NarInfoRecord::render` | $O(R \log R + N)$ | $O(R + N)$ | No | Sorted reference formatting via `NarInfoFingerprint` |
| `CacheProxyService::fetch_narinfo` | One `get_object` RPC + $O(N)$ | $O(N)$ | Yes (proxy GET) | Single-RPC port bound plus `MAX_PROXY_OBJECT_BYTES` check |
| `CacheProxyService::fetch_nar` | One `get_object` RPC + $O(B)$ | $O(B)$ | Yes (proxy GET) | Single-RPC port bound plus `MAX_PROXY_OBJECT_BYTES` check |
| `publish_signed_closure_entry` | Two `put_object` RPCs + $O(B + N)$ | $O(N)$ | No | Sequential `nar/<file>` then `<hash>.narinfo` upload |
| `dump_path_to_nar` | $O(B + E \log E)$ | $O(E + D)$ (depth $D$) | Yes (worker NAR) | Streaming buffered write with sorted directory entries |

## ADRs and Trust-Boundary Commits

- [ADR 0031](../../adr/0031-in-tree-nar-signing-and-leased-cache-proxy.md): In-tree NAR signing and leased cache proxy (`Trust-Boundary: specification`).
- `Trust-Boundary: verifier`: `crates/bin/nomos-offload-worker/tests/nar_nix_oracle.rs` and `crates/bin/nomos-cell/tests/cache_proxy_smoke.rs`.

## Deletes

- None.

## Depends On

- Slice 20 (`nomos-core::nix::{StorePathBasename, NarInfoFingerprint}`).
- Slice 21 (`flake.nix` and `nix/lib/build-nomos.nix`).

## Unchecked

- Live GCS network round-trips over `GcsObjectStore` (verified in unit/smoke tests against an in-memory `ObjectStore` mock).
