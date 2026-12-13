# 06 — 20 TB Google Drive Packed Store & SQLite `fileId` Catalog (`crates/drive-store`)

- **Jujutsu Change ID:** `ovymvonm`
- **Crate:** [`crates/drive-store`](../../crates/drive-store/Cargo.toml)

## What We Built & Why

`crates/drive-store` implements the quota-safe storage layer designed specifically for Google Drive's hard limits (`325,000` quota units/min, `~3 writes/sec` sustained, `750 GiB/day`, `5M` item cap) while keeping personal Drive files strictly unreachable:

- **`src/oauth.rs` (217 LOC, pure Sans-I/O):** Enforces `https://www.googleapis.com/auth/drive.file` exclusively (rejecting broader scopes at construction), generates PKCE `S256` challenges, manages `MonoTime`-driven token expiry & refresh requests, and redacts raw tokens via `SecretString`.
- **`src/quota.rs` (182 LOC, pure Sans-I/O):** Deterministic `MonoTime` governor enforcing the `3 writes/sec` token bucket (burst 30), `< 300,000` units/min ceiling, `750 GiB/day` cap, and exponential backoff + deterministic jitter on HTTP `403`/`429`.
- **`src/bundler.rs` (152 LOC, pure Sans-I/O):** Routes blobs `<= 8 KiB` inline to SQLite WAL and packs larger blobs into compact `GRNB0001` Zstd bundles verified with BLAKE3 on unpack.
- **`src/catalog.rs` (198 LOC):** `rusqlite` WAL catalog (`PRAGMA page_size = 16384`) mapping `blake3_hash -> (gdrive_file_id, bundle_id, byte_offset, byte_len)` plus consistent SQLite Online Backup (`rusqlite::backup::Backup`) Zstd snapshot & restore.
- **`src/client.rs` (273 LOC):** Native IPv6 resumable uploads (`uploadType=resumable`) and direct `fileId` downloads (`GET /drive/v3/files/{fileId}?alt=media`) with **zero `files.list` calls anywhere on the hot path**.

## How to Inspect & Verify

```bash
cargo test -p drive-store --offline --target-dir target
cargo clippy -p drive-store --all-targets --offline --target-dir target -- -D warnings
```

`tests/bundle_dst.rs` verifies packing 10,000 blobs into 1 Zstd bundle, surviving 3 injected HTTP `429` bursts over IPv6 loopback, cold-reopening SQLite WAL, restoring from an online Zstd backup, bit-exact BLAKE3 reads, and `files_list_calls == 0`.
