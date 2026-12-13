# Note 01-R — Strict Sans-I/O + Tokio Architecture Boundary

- **Nodes:** Repo-wide convention (`node-cockpit`, `node-ctrl`, `node-vcs`, `node-agent-harness`, `node-ci-runner`)
- **`jj` Change:** `tuvpxons` — `refactor(auth): separate pure Sans-I/O core from tokio/gcp shell`
- **Key Files:**
  - [`src/core/mod.rs`](../../src/core/mod.rs) — Pure Sans-I/O core boundary
  - [`src/core/auth.rs`](../../src/core/auth.rs) — Pure config validation, `CredentialStrategy` planning, redaction-safe header summary
  - [`src/core/cli.rs`](../../src/core/cli.rs) — Pure CLI + `EnvSnapshot` parser
  - [`src/shell/mod.rs`](../../src/shell/mod.rs) — Imperative Tokio / SDK boundary
  - [`src/shell/gcp_auth.rs`](../../src/shell/gcp_auth.rs) — Tokio + `google-cloud-auth` adapter
  - [`src/lib.rs`](../../src/lib.rs) & [`src/main.rs`](../../src/main.rs)

---

## Architecture Concepts Learned

1. **Functional Core (`src/core/*`) vs. Imperative Shell (`src/shell/*`):**
   - **`core` has zero I/O dependencies:** No `tokio`, no `google-cloud-auth`, no `http`, no `std::env`, no `std::fs`, no `Instant::now()`.
   - **`core` operates on pure values:** `GcpAuthConfig -> CredentialStrategy`, `(args, EnvSnapshot) -> CliCommand`, and `AuthHeaderSnapshot<'_> -> AuthStatus`.
   - **`shell` owns Tokio & side effects:** Reads `std::env`, builds `google_cloud_auth::credentials::Credentials`, awaits `.headers(...)` on the Tokio reactor, and passes borrowed `&str` slices back into `core::auth::summarize_headers`.

2. **Why This Pays Off Immediately:**
   - All validation, CLI parsing, and token-redaction tests in `src/core/*` run as fast, deterministic, synchronous `#[test]` cases—no Tokio runtime or mocked HTTP server required.
   - Only `shell::gcp_auth` needs `#[tokio::test]` (because `google-cloud-auth`'s `TokenCache::new` spawns a background Tokio refresh task).
   - This exact boundary prepares us for Drive's quota-bucket FSM (Phase 5), the `petgraph` DAG reconciler (Phase 2), and Deterministic Simulation Testing (DST) across the cluster.

---

## Inspect & Verify

```bash
cargo test --target-dir target
cargo run --target-dir target -- auth-check --impersonate-sa green-infra-deployer@moiric.iam.gserviceaccount.com
```

---

## Learning Links

- **Sans-I/O Pattern ("Network Protocols Without I/O"):** https://sans-io.readthedocs.io/
- **Rust Async & Tokio Runtime Model:** https://tokio.rs/tokio/tutorial
- **Functional Core, Imperative Shell (Gary Bernhardt):** https://www.destroyallsoftware.com/screencasts/catalog/functional-core-imperative-shell
