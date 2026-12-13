# Slice 13: Estate Zone and Content-Addressed Hybrid Age Vault

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/13-hybrid-vault`
- **Issue.** none

## Goal

Define the `estate/` subtree isolation boundary and deliver content-addressed ciphertext storage via `CipherBlobStore` in `nomos-cipher` and `LocalAgeVault` in `nomos-cipher-age-vtpm::vault`.
`LocalAgeVault` stores `age` ciphertext blobs keyed by lowercase BLAKE3 hex digest under `0700` directories with `0600` atomic write-then-rename files, verifies digests on both `put_ciphertext` and `get_ciphertext`, handles identical duplicate puts idempotently, and lists stored digests in deterministic sorted order.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | | Untouched |
| Port | `crates/ports/nomos-cipher/src/lib.rs` | Add `CipherBlobStore` trait over `nomos_core::resource::Digest` |
| App | | Untouched |
| Adapter | `crates/adapters/nomos-cipher-age-vtpm/src/vault.rs`, `crates/adapters/nomos-cipher-age-vtpm/src/lib.rs`, `crates/adapters/nomos-cipher-age-vtpm/tests/vault_blob_store.rs` | Implement `LocalAgeVault` satisfying `CipherBlobStore`, re-export it, and add integration tests |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| 32-byte cryptographic `Digest` | `crates/core/nomos-core/src/resource.rs` | Content-addressed blob key (`Digest::from_bytes`, `Digest::from_hex`, `Digest::as_bytes`) |
| Atomic `0600` file write and `0700` dir helper | `crates/adapters/nomos-cipher-age-vtpm/src/vault_io.rs` | `write_atomic` and `ensure_private_dir` for race-free blob persistence |
| BLAKE3 digest helper | `crates/adapters/nomos-cipher-age-vtpm/src/vault.rs` | `blake3_digest` for verifying ciphertext integrity on put and get |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Content-addressed ciphertext port contract | `crates/ports/nomos-cipher/src/lib.rs` (`CipherBlobStore`) | Duplicate blob-store port traits in `app/` or other `ports/` crates |
| Local `0700`/`0600` BLAKE3-verified ciphertext blob vault | `crates/adapters/nomos-cipher-age-vtpm/src/vault.rs` (`LocalAgeVault`) | Duplicate local filesystem content-addressed blob stores in `crates/bin/` or `crates/app/` |

## Oracle

- `crates/adapters/nomos-cipher-age-vtpm/tests/vault_blob_store.rs`:
  - Round-trip `put_ciphertext`, `get_ciphertext`, and sorted `list_digests` behavior.
  - POSIX permissions enforcement (`0700` directory mode and `0600` blob file mode).
  - Fail-closed digest mismatch rejection on `put_ciphertext` (specification oracle from [ADR 0028](../../adr/0028-estate-zone-and-hybrid-vault.md)).
  - Fail-closed tamper detection on `get_ciphertext` when a single byte of an on-disk blob is flipped.
  - Idempotent duplicate `put_ciphertext` when an identical verified blob already exists on disk.

## Complexity

Let $B$ be the ciphertext byte length of one blob, $N$ be the number of stored blobs in the vault directory, and $L$ be the total directory entry count.

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `LocalAgeVault::put_ciphertext` | $O(B)$ | $O(B)$ (temp write or existing-blob read) | No | Inspection (single BLAKE3 pass and atomic file write) |
| `LocalAgeVault::get_ciphertext` | $O(B)$ | $O(B)$ | No | Inspection (single file read and BLAKE3 verification pass) |
| `LocalAgeVault::list_digests` | $O(L + N \log N)$ | $O(N)$ | No | Inspection (single `read_dir` scan and sort of $N$ fixed-size `Digest`s) |

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: specification`: `docs/adr/0028-estate-zone-and-hybrid-vault.md`.
- `Trust-Boundary: verifier`: `crates/adapters/nomos-cipher-age-vtpm/tests/vault_blob_store.rs`.

## Deletes

- None.

## Depends On

- [ADR 0018](../../adr/0018-age-vtpm-cipher-adapter.md) (`nomos-cipher-age-vtpm` adapter and `vault_io` atomic primitives).
- [ADR 0024](../../adr/0024-serde-free-ports-and-stub-removal.md) (serde-free ports).

## Unchecked

- Google Cloud Storage (GCS) mirror adapter implementation and `estate/` subtree imports (`examples/fleet/` reference templates; private fleet trees remain external) are deferred to subsequent slices.
