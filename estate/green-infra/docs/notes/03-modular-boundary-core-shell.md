# Note 03 — Modular Isolated Crates (`boundary` / `reconciler` / `core` / `shell`) & Zero-Alloc Dataplane

- **Nodes:** Dataplane + Control-Plane Engine across `node-cockpit`, `node-ctrl`, `node-vcs`, `node-agent-harness`, `node-ci-runner`
- **`jj` Change:** `mkvvzmxo` — `feat(dataplane): isolate boundary/reconciler/core/shell crates with zero-alloc CoreEngine and adaptive crypto`
- **Isolated Workspace Crates:**
  - [`crates/boundary`](../../crates/boundary/) (`#![no_std]`, `#![forbid(unsafe_code)]`, zero external deps) — `BufPool` (single-packet + GSO super-buffers, safe zero-alloc disjoint batch splitter), `CipherTask`, `DecryptedRx`, `EcnCodepoint`, `CoreOutput`, `KeyTableUpdate`, `RingBuf`, `SliceWriter`.
  - [`crates/reconciler`](../../crates/reconciler/) (`green-reconciler`, `#![no_std]`, `#![forbid(unsafe_code)]`) — Modularized `petgraph::StableDiGraph` engine (`types.rs`, `hash.rs`, `dag.rs`, `scheduler.rs`, `propagation.rs`, `transitions.rs`, `recovery.rs`), Pure-IPv6 `moiric` `topology/`, pure `auth.rs` & `cli.rs`, and Tier 1 DST chaos harness.
  - [`crates/core`](../../crates/core/) (`package = "core"`, `[lib] name = "green_core"`, `#![forbid(unsafe_code)]`) — Tier 2 single-threaded deterministic dataplane: `CoreEngine::poll`, zero-cost AOP `PollAspect`, 3-level `TimerWheel` (1ms / 64ms / 4s), `quic_adapter` (`quinn-proto`, `outer_pmtu - 80`, ECN bridge, GSO coalescing), `inner_ip` (48B IPv6+UDP), and `sanstun` (`Noise_IKpsk2` handshake + 2048-bit `ReplayWindow`).
  - [`crates/shell`](../../crates/shell/) — Tier 3/4 async I/O & adaptive crypto: `ArcSwap<KeyTable>` (`key_store.rs`), adaptive ChaCha20-Poly1305 (`< 8` inline, `>= 8` `rayon` in `crypto.rs`), edge decryption + tag verification before `core`, `quinn-udp` GSO/GRO/ECN (`udp_io.rs`), single-threaded `DataplaneDriver`, plus `runtime.rs`, `wal.rs`, and `gcp_auth.rs`.

---

## Hard Invariants & Verification Gates

1. **80-Byte Tunnel Buffer Layout:**
   - `[0..16]`: WireGuard transport header (16B: `receiver_index`, type, `nonce`)
   - `[16..64]`: Inner IPv6 (40B) + UDP (8B) header with RFC 8200 pseudo-header checksum & ECN
   - `[64..len-16]`: `quinn-proto` QUIC payload clamped to `outer_pmtu - 80`
   - `[len-16..len]`: Poly1305 authentication tag tailroom (16B)
2. **Zero-Allocation Hot Path (`zero_alloc.rs`):** `CoreEngine::poll` writes strictly into caller-supplied `&mut [T]` slices and pre-allocated `BufPool` slots (`alloc_count == 0` verified with a counting `GlobalAlloc`).
3. **Edge Decryption (`crypto.rs`):** Inbound packets are Poly1305-verified in `shell` before reaching `core`; tampered or unknown-key packets are dropped and their `BufHandle`s recycled immediately.
4. **Adaptive Crypto Dispatch & GSO Contiguity:** Single batches or GSO super-buffers with `< 8` segments encrypt/decrypt inline; bursts with `>= 8` segments fan out across `rayon` (`par_chunks_mut` / `par_iter_mut`).
5. **AOP Hooks (`aspects.rs`):** `PollAspect` (`NoopAspect`, `MetricsAspect`, `ChainAspect`) provides zero-cost cross-cutting instrumentation without allocations.

---

## Inspect & Verify

```bash
# Boundary Gate (core MUST NOT pull tokio, rayon, quinn-udp, or arc-swap)
cargo tree -p core --offline

# Strict #![no_std] check
cargo check -p boundary -p green-reconciler --offline --target-dir target

# Allocation, Determinism, MTU/Tailroom, DST, Adaptive Crypto & Group-Commit gates
cargo test --workspace --offline --target-dir target

# Zero-warning lint gate
cargo clippy --workspace --all-targets --offline --target-dir target -- -D warnings
```

---

## Learning Links

- **Sans-I/O & Zero-Alloc Dataplanes (`quinn-proto` / `quinn-udp`):** https://docs.rs/quinn-proto/latest/quinn_proto/
- **Hierarchical Hashed Timer Wheels (Varghese & Lauck):** https://dl.acm.org/doi/10.1145/41457.37504
- **Lock-Free Read-Mostly Tables (`arc-swap`):** https://docs.rs/arc-swap/latest/arc_swap/
- **Data-Parallel Work Stealing (`rayon`):** https://docs.rs/rayon/latest/rayon/
