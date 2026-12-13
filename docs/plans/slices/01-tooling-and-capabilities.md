# Slice 01: Capability Registry, Verifiers, Jujutsu Config, and Nix Tooling

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/01-tooling-and-capabilities`
- **Issue.** none

## Goal

Establish the single-owner capability registry in `docs/architecture/capabilities.toml`, enforce it alongside change-template and stack-boundary checks in `nomos-xtask`, provide shared Jujutsu configuration via `.config/jj/nomos.toml`, and add the root `flake.nix` with reusable NixOS modules under `nix/modules/`.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | | Untouched |
| Port | | Untouched |
| App | | Untouched |
| Adapter | | Untouched |
| Bin | `crates/bin/nomos-xtask` | Add `capabilities`, `change_template`, and `jj_setup` verifiers |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Trust-boundary verification | `crates/bin/nomos-xtask/src/trust.rs` | Checks commit stack boundaries under `cargo xtask stack check` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Capability registry verification | `crates/bin/nomos-xtask/src/capabilities.rs` | Ad-hoc duplicate capability checks |
| Change-template verification | `crates/bin/nomos-xtask/src/change_template.rs` | Ad-hoc PR or slice-card section checks |
| Jujutsu repo setup | `crates/bin/nomos-xtask/src/jj_setup.rs` | Manual edits to `.jj/repo/config.toml` for shared aliases |

## Oracle

- Unit tests and negative controls in `crates/bin/nomos-xtask/src/capabilities.rs`, `change_template.rs`, and `jj_setup.rs`.
- `cargo xtask capabilities check` against `docs/architecture/capabilities.toml`.
- `cargo xtask check-change-template --file docs/plans/slices/01-tooling-and-capabilities.md`.
- `cargo xtask check-trust-boundary --base 4c21a521`.
- `nix eval` syntax verification on `flake.nix` and `nix/modules/*.nix`.

## Complexity

exempt: verification tooling, repository configuration, and Nix packaging only

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: specification`: `docs/architecture/capabilities.toml` registering the six core single-owner capabilities as `planned` ([ADR 0022](../../adr/0022-hexagon-slices-and-complexity-evidence.md)).
- `Trust-Boundary: verifier`: `crates/bin/nomos-xtask/src/` additions (`capabilities.rs`, `change_template.rs`, `jj_setup.rs`, `lib.rs`, `main.rs`, `trust.rs`).

## Deletes

- None.

## Depends On

- Slice 00 (`stack/v0.3.0-alpha.1/00-governance-and-toolchain`).

## Unchecked

- Live NixOS VM boot of `nomos-cell` and `nomos-loom` modules.
- CI execution of `capabilities check` and `check-change-template` on pull requests.
