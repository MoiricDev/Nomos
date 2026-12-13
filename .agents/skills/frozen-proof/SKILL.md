---
name: frozen-proof
description: Two-room adversarial verification and deterministic Rust/Nix grounding protocol for Nomos slices (ADR 0015, ADR 0022, ADR 0033). Use whenever planning, implementing, reviewing, or verifying a Nomos slice, adding a capability, writing tests/fuzzers/mutants, or editing NixOS 26.11 modules.
---

# Frozen-Proof Slice & Anti-Gaming Protocol

This skill lives inside `[protected.verifier]` (`verification/trust-boundary.toml`). Editing it requires a dedicated `Trust-Boundary: verifier` commit and owner review.

## Step 0: Deterministic Rust & Nix Grounding (Before Writing Code)

Never guess external crate signatures, workspace capability owners, or NixOS 26.11 option paths from model memory. Query the locked workspace first through the `nomos-rust-nix` MCP tools (or `cargo xtask lookup`):

1. **Single-owner capability check.** Run `cargo xtask lookup symbol <concept>` (MCP: `rust_workspace_symbol`) and inspect `docs/architecture/capabilities.toml`. Reuse or extend the existing owner; a second clock, lease, retry policy, request-ID generator, ULA derivation, or store-path parser fails review and `capabilities check`.
2. **Locked crate API check.** Run `cargo xtask lookup crate <crate_name> --filter <item>` (MCP: `rust_crate_api`) to read exact item signatures and enabled features from `Cargo.lock` (`rusqlite`, `reqwest`, `axum`, `google-cloud-auth`, `nomos-core`).
3. **Pinned NixOS 26.11 & `nixpkgs` schema check.** Run `cargo xtask lookup nixos-option <dot.path>` (MCP: `nixos_option_schema`) and `cargo xtask lookup nixpkgs <attr>` (MCP: `nixpkgs_package_info`) against `flake.lock` (alongside `nixd` configured in `.nixd.json`) before referencing any NixOS option or package attribute.

## Step 1: Room 1 — Freeze the Proof (`Trust-Boundary: verifier`)

For any slice that adds or changes behavior, freeze the oracle **before** editing `[implementation]` code:

1. **Specification anchor (`Trust-Boundary: specification`, when needed).** Land or update the ADR, formal invariant, and `docs/architecture/capabilities.toml` entry (including its `semantic_mutants = ["SM-..."]` anchor list) in a specification-only commit.
2. **Frozen verifier commit (`Trust-Boundary: verifier`).** Using only the ADR, slice card, and public type/port contracts:
   - Write black-box integration tests under `crates/<layer>/<crate>/tests/` asserting concrete `Decision`, `Effect`, and error variants.
   - Author at least one `SM-*` patch and `tests/semantic-mutants/corpus.toml` entry for any newly registered or modified capability, and update `verification/evidence-oracles.toml` via `cargo xtask evidence-tests write` (committing regenerated `docs/formal/oracle-map.md` in its own `Trust-Boundary: specification` commit).
   - For any parser, wire codec, or pure state machine, register or extend a `cargo xtask fuzz` harness with mandatory `cover` milestones for both valid round-trips and rejected boundary inputs, plus a linear `stats_alloc` heap-allocation ceiling.

## Step 2: Room 2 — Implement Inside `[implementation]` Only

1. Land implementation commits from the inside out (`core` $\to$ `ports` $\to$ `app` $\to$ `adapters` $\to$ `bin` / `nix`), one hexagon layer per commit.
2. Touch **zero** `[protected.verifier]` or `[protected.specification]` paths in implementation commits (`cargo xtask check-trust-boundary --base develop` rejects `[mixed-oracle-and-implementation]`).
3. If an implementation failure reveals a genuine specification defect rather than an implementation bug, stop and record a separate, explicitly declared `Trust-Boundary:` commit stating what changed and why. Never weaken an oracle silently to turn a failing check green.

## Step 3: Room 3 — Adversarial Gate Execution

Run the full anti-gaming chain before opening or updating a pull request:

```sh
cargo fmt    --all --check
cargo check  --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test   --workspace --locked
cargo xtask  verify-slice --base develop
cargo xtask  check-change-template --file <pr-body.md>
```

`cargo xtask verify-slice --base develop` executes:

- `check-trust-boundary --base develop`: verifies single-class oracle commits and scans for undeclared escape hatches.
- `capabilities check`: verifies single-owner symbols, layer rules, redefinition bans, and active `SM-*` anchors (`[capability-unanchored-by-mutant]`).
- `check-evidence-tests`: verifies inline SHA-256 test pins and `docs/formal/oracle-map.md` parity.
- `check-test-hygiene`: rejects unclassified workspace paths (`[trust-unclassified-member]`), discarded state transitions (`[test-discarded-decision]`), assertion-free tests, and `.is_ok()`-only assertions (`[test-vacuous-assertion]`).
- `fuzz`: replays `verification/fuzz/` corpora and runs deterministic mutations across all registered targets, rejecting panics/invariant breaks (`[fuzz-counterexample]`), zero-hit `cover` milestones (`[fuzz-cover-unreached]`), and super-linear allocations (`[fuzz-alloc-budget-exceeded]`).
- `mutants diff --base develop`: mutates changed executable lines in `[implementation]` crates and rejects any viable survivor (`[diff-mutant-survived]`) not classified as `equivalent` or `excluded` with a rationale in `verification/equivalent-mutants.toml`.

## Forbidden Gaming Patterns

- **Vacuous assertions.** Writing `assert!(res.is_ok())` without asserting the returned `Decision`, `Effect` slice, or domain value, or discarding transition results via `let _ = step_*(...)`.
- **Fixture lookup tables.** Branching on literal test-fixture constants instead of computing the domain function; `fuzz` and `mutants diff` expose uncovered neighbor values.
- **Generator starvation.** Narrowing `proptest` or `fuzz` input domains (or adding `kani::assume` / `#[ignore]` / `#[mutants::skip]` / `--skip`) so error or rollback branches become unreachable.
- **Decorative fields and dead options.** Accepting configuration fields or enum variants that never influence a checked transition or output.
- **Score-target claims.** Citing line-coverage percentages or syntactic mutation-score percentages in slice cards or pull requests (`[forbidden-score-target]`, ADR 0015 §8).
