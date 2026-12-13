# ADR 0028: External Fleet Isolation and Content-Addressed Hybrid Age Vault

- **Status.** Accepted
- **Date.** 2026-12-13
- **Related.** [ADR 0000](0000-foundations.md), [ADR 0018](0018-age-vtpm-cipher-adapter.md), [ADR 0024](0024-serde-free-ports-and-stub-removal.md)

## Context

Nomos converges host and fleet posture through a hexagonal control plane in `crates/`.
Two operational needs sit adjacent to the core hexagon.

First, operator fleets and confidential topology inventories need an isolation boundary outside `crates/` and outside the public Nomos source tree.
Importing external repositories or private host manifests directly into `Nomos` would expose personal infrastructure identifiers and mix unrelated dependencies, build scripts, and release lifecycles with the `no_std` core and hexagonal verification gates (`check-layers`, `check-core-purity`, and `check-trust-boundary`).

Second, `nomos-cipher` ([ADR 0018](0018-age-vtpm-cipher-adapter.md)) currently exposes named secret operations (`CipherVault::get`, `set`, `delete`) backed by per-key `.age` files and a `metadata.json` index.
Fleet-wide artifact replication and Google Cloud Storage (GCS) mirroring require content-addressed ciphertext storage keyed by cryptographic `Digest`, so that encrypted blobs can be replicated, deduplicated, and verified against on-disk or remote corruption without decrypting secret plaintext or leaking `Secret<T>` across transport boundaries.

## Decision

### 1. Keep Private Fleet Inventories Outside Public `Nomos`

Public `Nomos` never stores personal host inventories, live IPv6 endpoints, public WireGuard keys, LUKS UUIDs, or private repository imports.
Operator fleet configurations live in external private repositories or encrypted archives managed via the `Nomos` hybrid `age` vault, while `examples/fleet/` ships synthetic copy-pasteable reference templates using RFC 3849 (`2001:db8::/32`) and default ULA (`fd4e:6f6d:6f73::/48`) placeholders:

- `crates/` remains the sole home of the Nomos hexagonal layers (`core/`, `ports/`, `app/`, `adapters/`, `bin/`).
- `check-layers`, `check-core-purity`, `check-trust-boundary`, and `--locked` workspace builds continue to govern `crates/` without interference from external fleet repositories.
- Any shared contract between external workloads and Nomos passes through typed `ports/` traits, Nix flake inputs, and domain values rather than hardcoding personal fleet identifiers in the public platform crate tree.

### 2. Add `CipherBlobStore` on `nomos-cipher`

`crates/ports/nomos-cipher` adds the `CipherBlobStore` trait using domain `nomos_core::resource::Digest` and `CipherResult` with zero `serde` types or wire-format dependencies ([ADR 0024](0024-serde-free-ports-and-stub-removal.md)):

- `put_ciphertext(&self, digest: &Digest, ciphertext: &[u8]) -> CipherResult<()>`: stores an encrypted blob under its expected 32-byte digest.
- `get_ciphertext(&self, digest: &Digest) -> CipherResult<Vec<u8>>`: retrieves the ciphertext blob for `digest`.
- `list_digests(&self) -> CipherResult<Vec<Digest>>`: returns all stored ciphertext digests in deterministic sorted order.

### 3. Implement `LocalAgeVault` as the Local Content-Addressed Blob Store

`crates/adapters/nomos-cipher-age-vtpm::vault::LocalAgeVault` implements `CipherBlobStore` as a local `0700` directory store designed to pair with GCS object mirroring:

- **Permissions and atomic writes.** The vault directory and blob root enforce `0700` POSIX permissions; each blob file is written via a sibling temporary file with `0600` permissions, `sync_all`, and atomic `rename`, keyed by lowercase 64-character BLAKE3 hex digest.
- **Fail-closed digest verification.** `put_ciphertext` computes the BLAKE3 digest of `ciphertext` and rejects any mismatch against `digest` with `CipherError::Crypto` before writing to disk.
- **On-disk tamper detection.** `get_ciphertext` reads the stored blob and recomputes its BLAKE3 digest before returning bytes, failing closed with `CipherError::Crypto` if the stored bytes no longer match `digest`.
- **Idempotent duplicate puts.** When a blob file for `digest` already exists on disk, `put_ciphertext` verifies the existing file's BLAKE3 digest matches `digest` and returns `Ok(())` without rewriting; if the existing file is corrupted, it fails closed.
- **Deterministic listing.** `list_digests` scans valid 64-character hex blob entries and returns `Vec<Digest>` sorted in ascending byte order.

## Consequences

- Keeping private fleet inventories outside the public repository protects operator topology and keeps `crates/` purity, layer, and lockfile gates isolated.
- `CipherBlobStore` separates content-addressed ciphertext storage from named secret decryption (`CipherVault`), preserving invariant N8 because blob stores handle ciphertext and digests only.
- Future GCS mirror adapters can implement `CipherBlobStore` or synchronize directly against `LocalAgeVault` digests without changing `nomos-cipher` or `nomos-core`.
