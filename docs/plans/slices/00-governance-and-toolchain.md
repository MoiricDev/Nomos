# Slice 00: Phase 0 Governance, Templates, and Toolchain Uplift

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/00-governance-and-toolchain`
- **Issue.** none

## Goal

Establish hexagon slice governance under [ADR 0022](../../adr/0022-hexagon-slices-and-complexity-evidence.md). Add the pull-request and issue templates, protect those templates and `docs/architecture/capabilities.toml` in `verification/trust-boundary.toml`, add the `develop` branch ruleset and CI base resolution, fix stale documentation, and uplift the pinned Rust toolchain to 1.100.1.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | | Untouched |
| Port | | Untouched |
| App | | Untouched |
| Adapter | | Untouched |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Trust-boundary verification | `crates/bin/nomos-xtask/src/trust.rs` | Protects the new specification and verifier paths across every commit |
| Ruleset and workflow validation | `crates/bin/nomos-xtask/src/release.rs` | Validates both `main.json` and `develop.json` against `.github/workflows/ci.yml` |
| Workflow SHA pin verification | `crates/bin/nomos-xtask/src/pins.rs` | Verifies updated action SHAs in `.github/workflows/ci.yml` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Slice workflow and complexity evidence policy | `docs/adr/0022-hexagon-slices-and-complexity-evidence.md`, `docs/formal/complexity-evidence.md` | Ad-hoc slice or complexity formats in other docs |
| `develop` branch ruleset definition | `.github/rulesets/develop.json` | Divergent branch protection rules for `develop` |

## Oracle

- `crates/bin/nomos-xtask/src/release.rs::tests::the_rulesets_require_the_jobs_ci_defines` (unit test validating `.github/rulesets/main.json` and `.github/rulesets/develop.json` against `.github/workflows/ci.yml`).
- `cargo xtask check-trust-boundary --base main` and `cargo xtask check-workflow-pins` (verifier gates over commit declarations and pinned workflow SHAs).
- `lint_prose.py` over every modified Markdown document.

## Complexity

exempt: governance, documentation, and toolchain pin only

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: specification`: [ADR 0022](../../adr/0022-hexagon-slices-and-complexity-evidence.md) and [complexity-evidence.md](../../formal/complexity-evidence.md).
- `Trust-Boundary: verifier`: `verification/trust-boundary.toml` protection for templates and `docs/architecture/capabilities.toml`.
- `Trust-Boundary: verifier`: `.github/` templates, `CODEOWNERS`, `.github/rulesets/develop.json`, and `the_rulesets_require_the_jobs_ci_defines`.
- `Trust-Boundary: specification`: [ADR 0000](../../adr/0000-foundations.md) amendment for the Rust 1.100.1 toolchain pin.
- `Trust-Boundary: verifier`: `rust-toolchain.toml`, root `Cargo.toml`, and `.github/workflows/ci.yml` uplift and `develop` base resolution.

## Deletes

- No code deleted. Retires obsolete local bookmarks outside git history.

## Depends On

- None.

## Unchecked

- Live GitHub Actions execution on `develop` and `pull_request` events against the updated `ci.yml` base-resolution logic.
- Host-side import of `.github/rulesets/develop.json` in repository settings.
