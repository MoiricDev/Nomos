# `green-infra` Project Rules

Follow the parent workspace rules in `../AGENTS.md`, plus these project-specific conventions:

## Language & Tooling Constraints
- **No Python:** Do not use Python in `green-infra` source code, scripts, helper one-liners, or CLI verification commands. Prefer Rust, Nix, or standard POSIX shell utilities (`jq`, `rg`, `wc`, `curl`).
- **Rust Toolchain:** Keep the compiler pinned to `1.100.x` via `rust-toolchain.toml`.
- **VCS:** Use Jujutsu (`jj`). Record each milestone's stable Change ID in `docs/PLAN.md` and document learnings with links in `docs/notes/`.

## Modularity, File Size & AOP Discipline
- **Small Focused Files:** Target `<= 250–300` lines per `.rs` file (hard cap `<= 350` lines). Split modules cleanly by responsibility; never grow monolithic files.
- **Zero Duplication & Shared AOP Hooks:** Place shared zero-alloc contracts in `crates/boundary` and cross-cutting instrumentation/composition behind zero-cost trait hooks (`PollAspect`, `SliceWriter`, `WalStorage`, `ProviderExecutor`).

## Architecture: Isolated Crates & Hard Invariants
- **`crates/boundary` (`#![no_std]`, `#![forbid(unsafe_code)]`, zero external deps):** Fixed-slab `BufPool` (single-packet + GSO super-buffers), descriptors (`CipherTask`, `DecryptedRx`, `EcnCodepoint`, `CoreOutput`), `KeyTableUpdate`, and bounded `RingBuf` / `SliceWriter`.
- **`crates/reconciler` (`green-reconciler`, `#![no_std]`, `#![forbid(unsafe_code)]`):** Deterministic `petgraph::StableDiGraph` reconciler (`MonoTime`, Generation Fencing, Merkle-DAG causal invalidation, `Suspect` zombie recovery, topology invariants, pure auth/CLI).
- **`crates/core` (`package = "core"`, `[lib] name = "green_core"`, `#![forbid(unsafe_code)]`):** Tier 2 single-threaded Sans-I/O dataplane. **MUST NOT** depend on `tokio`, `rayon`, `quinn-udp`, `arc-swap`, or `std::time::Instant` / `SystemTime`; all time is injected as `now_ns: u64`. **Zero hot-path heap allocations** inside `CoreEngine::poll`.
- **`crates/shell` (`shell`, Tier 3/4 async I/O):** Owns `tokio`, `ArcSwap<KeyTable>`, adaptive ChaCha20-Poly1305 (`< 8` inline, `>= 8` `rayon`), edge decryption + tag verification before `core` (dropping tampered packets & recycling `BufHandle`s immediately), `quinn-udp` GSO/GRO/ECN, and Group-Commit WAL fsyncing.
- **Packet Buffer Layout (80B total tunnel overhead):** `[0..16]` WG transport header (16B), `[16..64]` inner IPv6+UDP (48B), `[64..len-16]` `quinn-proto` payload (`<= outer_pmtu - 80`), `[len-16..len]` Poly1305 tag tailroom (16B).

## Verification Gates
- **Allocation Gate:** `CoreEngine::poll` steady-state RX/TX test asserts `alloc_count == 0` under a counting `GlobalAlloc`.
- **Determinism & MTU/Tailroom Gates:** Identical `(now_ns, rx_batch)` sequences produce byte-identical outputs, and `64 + quic_payload_len + 16 <= outer_pmtu` holds across PMTU sweeps.
- **Boundary Gate:** `cargo tree -p core` MUST NOT contain `tokio`, `rayon`, `quinn-udp`, or `arc-swap`.
- **Lint Gate:** `cargo clippy --workspace --all-targets -- -D warnings` must pass cleanly.

## Security & Credentials
- Never print, log, or store raw OAuth tokens, refresh tokens, or API keys in source files, tests, or terminal output.
- Keep `green-infra` GCP auth (ADC / Service Account impersonation) strictly separate from Google Drive (`drive.file` scope) auth.

## Local Device Deployment Path
- **Pinned Deployment Directory:** `~/.local/opt/green-infra/` (bins in `bin/{infra-ui,node-ctrl,node-vcs,green-infra}`, symlinks in `~/.local/bin/`, GNOME launcher in `~/.local/share/applications/green-infra-cockpit.desktop`, on-demand user systemd service in `~/.config/systemd/user/green-infra-ctrl.service`).
- **Update Rule:** Whenever changes are made to `infra-ui`, `node-ctrl`, `node-vcs`, `metron-jail`, `cockpit-leptos`, or `green-infra`, run `./scripts/install-local.sh` so the pinned installation and checksum stamp (`~/.local/opt/green-infra/VERSION`) update atomically without disrupting an open session.
