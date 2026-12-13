# Note 00 — Workspace Bootstrap & Planning Cadence

- **Nodes:** `node-cockpit` (ephemeral laptop workbench)
- **`jj` Changes:**
  - `txxpuxyw` — `chore(init): bootstrap green-infra workspace with jj, rust 1.100.0, and petgraph`
  - `vxmxloor` — `docs(plan): add durable development plan and bootstrap learning note`
- **Key Files:**
  - [`Cargo.toml`](../../Cargo.toml)
  - [`rust-toolchain.toml`](../../rust-toolchain.toml)
  - [`.gitignore`](../../.gitignore)
  - [`docs/PLAN.md`](../PLAN.md)

---

## What We Built & Why

1. **Jujutsu (`jj`) colocated repository (`jj git init`):**
   - Gives every piece of work a **stable Change ID** (e.g., `txxpuxyw`) that never changes even when we amend commits or rebase history. That makes linking learning notes and plan milestones to exact code states durable over time.
   - Colocation keeps standard `.git` tooling compatible while letting us work natively with `jj` (`jj log`, `jj new`, `jj describe`, `jj squash`).

2. **Pinned Rust `1.100.0` toolchain ([`rust-toolchain.toml`](../../rust-toolchain.toml)):**
   - Pins `channel = "1.100.0"` so `cargo` and `rustc` remain deterministic across the laptop (`node-cockpit`), CI (`node-ci-runner`), and future Nix builds even as `stable` advances.
   - Uses Rust `edition = "2024"`.

3. **`petgraph` (`0.8.3`) in [`Cargo.toml`](../../Cargo.toml):**
   - Will power Phase 2's infrastructure dependency DAG: representing VPCs, `IPV6_ONLY` subnets, firewall rules, service accounts, VMs, and storage dependencies as a typed directed graph so we can validate security invariants (e.g., no external IP or LLM secret edge on `node-agent-harness`) and compute topological apply/destroy order before touching GCP.

4. **Official Google Cloud SDK for Rust vs. rolling our own `googleapis`:**
   - Google launched the official [`googleapis/google-cloud-rust`](https://github.com/googleapis/google-cloud-rust) SDK (GA Sept 2025, 140+ APIs).
   - We will use the official modular crates (`google-cloud-auth`, `google-cloud-compute-v1`, etc.) for GCP APIs rather than hand-rolling auth/transport around raw `googleapis` protos.
   - For APIs not in `google-cloud-rust` (notably **Google Drive v3** for our 20 TB personal storage tier, and **Cloud Batch v1** if needed), we pair official auth/transport patterns with targeted REST/gRPC clients.

---

## Inspect & Verify

```bash
jj log
jj show txxpuxyw
rustc --version
cargo check
```

---

## Learning Links

- **Jujutsu (jj) Docs — Working with Changes & Change IDs:** https://docs.jj-vcs.dev/latest/working-copy/
- **Rustup Overrides (`rust-toolchain.toml`):** https://rust-lang.github.io/rustup/overrides.html#the-toolchain-file
- **`petgraph` Documentation (`DiGraph`, `toposort`, `is_cyclic_directed`):** https://docs.rs/petgraph/latest/petgraph/
- **Official Google Cloud SDK for Rust (`googleapis/google-cloud-rust`):** https://github.com/googleapis/google-cloud-rust
- **Crates.io `google-cloud-rust` Index:** https://crates.io/keywords/google-cloud-rust
