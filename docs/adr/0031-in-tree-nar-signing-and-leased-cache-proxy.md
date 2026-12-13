# ADR 0031: In-Tree NAR Signing and Leased Cache Proxy

- **Status.** Accepted
- **Date.** 2026-12-13

## Context

Spot offload workers build Nix derivations remotely and publish binary cache artifacts to object storage, while edge nodes fetch signed store paths without holding long-lived cloud credentials.
External binary cache crates (`nix-compat`, `opendal`, `aws-sdk-s3`) would expand the dependency graph and break hermetic lockfile builds.
Nomos also requires preemption-safe publication so a Spot worker interrupted mid-upload never leaves a `.narinfo` metadata file pointing to an absent NAR payload.

## Decision

### 1. In-Tree `nix-archive-1` NAR Serialization and Nixbase32 Digest

`nomos-core::offload::nar` owns `#![no_std]` binary cache records (`NarCompression`, `NarInfoRecord`, `CacheInfoRecord`, `CacheTokenScope`), bounded payload limits (`MAX_PROXY_OBJECT_BYTES`), and little-endian bit-packed Nixbase32 SHA-256 encoding (`encode_nixbase32_sha256`).
`nomos-offload-worker` implements deterministic `nix-archive-1` (`NAR`) serialization (`dump_path_to_nar`) supporting regular files, executable permission bits (`+x`), symlinks, and lexicographically sorted directories with 8-byte zero-padded framing and streaming SHA-256 hashing.

### 2. Ed25519 `.narinfo` Signing via `ring` and `TmpfsKeyGuard`

`nomos-offload-worker` signs canonical `NarInfoFingerprint` strings using `ring` Ed25519 keys formatted as `key-name:<base64>` and consumed through `TmpfsKeyGuard`.
Signing keys never appear in logs, serialized payloads, or CLI arguments.

### 3. Single-RPC `ObjectStore` Publication and Bounded `[::1]:7441` Proxy

`nomos-app::offload::CacheProxyService` serves `nix-cache-info`, `<32-char-nixbase32>.narinfo`, and `nar/<file>` over the sovereign single-RPC `nomos-cloud::ObjectStore` port.
`CacheProxyService` validates 32-character Nixbase32 hashes, rejects path traversal, enforces `MAX_PROXY_OBJECT_BYTES` (`256 MiB`), and supports both `Compression: none` (`nar/<filehash>.nar`) and `Compression: zst` (`nar/<filehash>.nar.zst`).
Publication via `publish_signed_closure_entry` writes `nar/<file>` before `nix-cache-info` and `<hash>.narinfo` so preemption never exposes dangling `.narinfo` entries.
`nomos-cell cache-proxy` binds an Axum router on `[::1]:7441` by default, and `nomos-loom` issues short-lived read-only cache leases (`TTL <= 900s`, `ReadOnlyPrefix("nix/")`) via `POST /v1/leases/gcs-cache`.

## Consequences

- `Cargo.lock` stays free of external cache or object-store SDK dependencies (`nix-compat`, `opendal`, `aws-sdk-s3`).
- `nomos-core::offload::nar` remains `#![no_std]`, panic-free, and independent of I/O or cryptography crates.
- Edge nodes read from `http://[::1]:7441` using short-lived leased access without storing static cloud credentials on disk.
