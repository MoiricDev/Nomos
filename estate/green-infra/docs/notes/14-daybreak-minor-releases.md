# Note 14 — Daybreak Security Minor-Release Sync (Step 22)

- **Milestone:** Step 22 (`jj` Change ID `pnlouolp`, child of Step 21 `uvlpyqvo 13bfa17f`)
- **Goal:** Sync [`green-infra`](../../) to the 5 SLSA-attested Daybreak security minor releases (`Nomos`, `FabricO11y`, `Hephaestus`, `Metron`, `Jacquard`), record all 6 Daybreak audit hardenings (including companion site `kennedy-mosoti-dev`), re-verify all `green-infra` gates, and refresh the pinned local install.

---

## 1. Synced Upstream Pins (`Cargo.toml`, `Cargo.lock`, `flake.nix`, `flake.lock`)

| Repository | Release Tag | Merged `main` Commit SHA (`rev`) | Upstream Consumed Versions |
| :--- | :--- | :--- | :--- |
| **`kmosoti/Nomos`** | `v0.2.1-alpha.1` | `ebdb9920fb64a669847d35453e216f98a5c20c42` | `0.2.1-alpha.1` (`nomos-core`, `nomos-cipher*`, `nomos-protocol*`, `nomos-cloud*`) |
| **`kmosoti/FabricO11y`** | `v0.1.1-alpha.2` | `5b3638fc79168068ef7e25f23e8321a0e079da64` | `0.1.1-alpha.2` (`fabric-client`, `fabric`, `admission-kernel`) |
| **`kmosoti/Hephaestus`** | `v0.1.1-alpha.1` | `58fc357a06ebf9349999b44296f73b2ad3d4306a` | `0.1.1-alpha.1` (`hephaestus-core`, `hephaestus-store*`) |
| **`kmosoti/Metron`** | `v0.1.1-alpha.1` | `d138627cee7a335be3ad8cd62c6d787a303b1d24` | `0.1.1-alpha.1` (`metron-sandbox`, `metron-wasm-aot-loader`) |
| **`kmosoti/Jacquard`** | `v0.1.1-alpha.1` | `dbd5c8b71507e896de122d43aed249c1f07f7859` | `0.1.1-alpha.1` (`iso-diagram`, `cockpit-leptos`, `telemetry-scene`, `cockpit-wiki`) |

*(Note: `.cargo/config.toml` local `[patch]` overrides point to clean local `main` checkouts at the exact SHAs above, so `cargo update -w` updated `Cargo.lock` crate versions while `Cargo.toml` and `flake.lock` record the exact 40-char `rev` pins and `narHash`es.)*

---

## 2. Six-Repo Daybreak Security Hardening Summary

1. **`kmosoti/Nomos` (`v0.2.1-alpha.1`):**
   - `nomos-protocol-quic` & `nomos-loom`: Extracts verified SPKI SHA-256 fingerprints via `ControlHandler::handle*_authenticated`, enforces `PeerRole::Authority` vs `PeerRole::Cell` isolation on `SubmitPlan`, caps handshakes/connections/streams/datagrams, and blocks replayed or divergent Plan redeliveries.
   - `nomos-loom` HTTP/SQLite/static assets: Refuses non-loopback plain HTTP without `--behind-tls-proxy`, enforces bearer auth across inspection/telemetry/SSE endpoints, blocks child-lease delegation, prunes/checkpoints SQLite rows, and rejects symlink/canonical-root escapes on `--web-assets-dir`.
   - `nomos-cloud-gcp` / `nomos-app` / `nomos-substrate-linux` / `nomos-cipher-age-vtpm`: Enforces strict GCP resource/CIDR grammars, `reqwest::Url` path building, origin-pinned LRO `selfLink` checks, disabled credentialed redirects, state+epoch UUIDv5 `requestId`, `settle_by` deadlines across `/proc/sys/kernel/random/boot_id` restarts, wireguard inner IPv6/UDP checks, and `Zeroizing<String>` SSH transport.
2. **`kmosoti/FabricO11y` (`v0.1.1-alpha.2`):**
   - Mutual 4-frame HMAC-SHA256 TCP loopback auth (`256-bit` nonces + `request_mac`) plus a bounded `250ms` `poll` pre-auth Slowloris gate ahead of `ConnectionWorkerPool`.
   - Fail-closed Greptime `engine_endpoint` bearer auth (`engine_auth_token_file`), `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC` credential loading, anchored `OwnedFd` `openat`/`fstat`/`renameat` live-state custody, umask-independent `0o700`/`0o600` modes, and `SO_PEERCRED` UDS checks.
   - Fair-share per-origin storage quotas, `untrusted_telemetry: true` MCP framing, terminal control/bidi escaping, bounded `FsChurnTracker` (`4096`), and protected-`main` SHA-pinned release builds (`v0.1.1-alpha.2` fixes bare Debian `git` pre-checkout install).
3. **`kmosoti/Hephaestus` (`v0.1.1-alpha.1`):**
   - Remediated 15 Daybreak findings across `hephaestus-server`, `hephaestus-jj`, `hephaestus-store-*`, and Nix/CI while keeping public downstream library traits unchanged.
   - Fail-closed `--http-auth-token-file` (`O_NOFOLLOW`, `0o077` mode check, constant-time SHA-256) on non-loopback HTTP & `/git/*`, concurrency/body (`<= 64 MiB`)/subprocess caps, single-pass changed-OID Git push indexing, and BLAKE3 + monotonic `txid` LTX restores (`<= 256 MiB`).
   - QUIC frame (`<= 16 MiB`) & `64 MiB` inflight caps, isolated read-only SQLite pools, paginated Merkle log verification, duplicate-key rejection in `jcs::canonicalize_json`, strict `GRNB0002` bounds, validated ID deserialization, sanitized client errors, and NixOS `/nix/store/*` credential guards.
4. **`kmosoti/Metron` (`v0.1.1-alpha.1`):**
   - `metron-provider-http`: Strict `base_url` validation rejecting userinfo, queries/fragments, shorthand/obfuscated numeric IPv4 SSRF literals, unspecified/multicast/link-local IPs, and `metadata.google.internal`, paired with chunk-bounded `read_bounded_body` and split UTF-8 SSE parsing.
   - `metron-mcp` & `metron-sandbox`: `MAX_SCHEMA_DEPTH = 16` + `MAX_MCP_ARGS_BYTES = 1 MiB` caps, `LaneBNative` `sha256` validation, systemd unit/XDG path validation, shared `O_NOFOLLOW` bounded regular-file reads, `O_CREAT | O_EXCL` receipts, `memfd` size caps, and protected-`main` release provenance.
5. **`kmosoti/Jacquard` (`v0.1.1-alpha.1`):**
   - `SwatchSource::validate` & `jacquard-loom-claude::prepare` enforce `symlink_metadata` canonical containment, `<= 512` files / `<= 32 MiB` bounds, and exclude sensitive untracked files (`.env*`, keys, `*secret*`, `*token*`).
   - `jacquard-renderer-chrome` / `playwright`: Replaced `file://` with ephemeral `127.0.0.1:0` loopback serving, isolated `0700` profiles, default Chromium sandboxing, CSP-locked `<iframe sandbox="allow-same-origin">` + HMAC-SHA256 probe auth, and CDP isolated worlds.
   - `cockpit-wiki` & `jacquard-xtask`: Plain-text escaping for nested image `alt` text, strict URL sanitization, Mermaid DoS budgets (`<= 16 KiB`, `<= 64` nodes, `<= 128` edges, `<= 32` zones), and lexical `purity`/non-empty `mutants` gates.
6. **`kmosoti/kennedy-mosoti-dev` (`v0.1.1-alpha.1`, companion portfolio site):**
   - Shares the same Daybreak security audit cohort (not a `green-infra` crate dependency): enforces protected-`main` ancestry + `Cargo.toml` version + `RELEASE-EVIDENCE.json` parity in `release.yml`, bounds `/wiki` & `/wiki/search` queries (`<= 256 B` raw, `<= 128 B` decoded, `<= 16` terms) over a startup-built index with semaphore/timeout concurrency limits, covers all public `Serialize` fields in `check_privacy_and_nda`, and replaces split operational literals with domain-separated BLAKE3 digests and redacted errors.

---

## 3. Verification & Local Installation Gates

```sh
# 1. Dependency boundary & workspace gates (CARGO_TARGET_DIR=/data/tmp/target-green-infra)
cargo tree -p core
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 2. Flake & atomic local installation (refreshes Jacquard hydrate WASM + ~/.local/opt/green-infra/VERSION)
nix eval --json .#upstreamPlatform
./scripts/install-local.sh
```
