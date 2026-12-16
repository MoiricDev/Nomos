# ADR 0040: Pure `#![no_std]` Domain Ports and Composable Capability Surfaces

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

Nomos enforces `#![no_std]` and strict dependency allowlists across `crates/core/` under [ADR 0016](0016-core-purity.md) and bans `serde` from `crates/ports/` under [ADR 0024](0024-serde-free-ports-and-stub-removal.md). Port crates under `crates/ports/` still linked the Rust standard library implicitly, which left room for operating-system paths, error wrappers, or runtime types to enter port signatures unnoticed. Inspecting all six port crates (`nomos-cipher`, `nomos-cloud`, `nomos-mesh`, `nomos-protocol`, `nomos-store`, and `nomos-substrate`) shows that their only remaining `std` references are `std::error::Error`, `std::fmt`, `std::future::Future`, and `std::pin::Pin`, all of which live in `core` on the pinned toolchain, plus heap containers from `alloc`.

At the outer edge of the hexagon, `docs/architecture/capabilities.toml` tracks twelve active single-owner capabilities in `nomos-core`, yet only a subset had programmatic entry points in `nomos-app` or command-line entry points in `nomos-ctl`. Newer capabilities such as `halda-edge-placement`, `silicon-governor`, `inference-dataplane`, and `sovereign-service-seam`, along with core primitives (`machine-driver`, `clock-stamp`, `lease-staleness`, `retry-policy`, and `request-id`), had no uniform Rust application facade and no stdin-to-stdout command pipeline. As a result, operators and sibling sovereign binaries (`signet`, `anvil`, `acumen`, `imprint`, `hexcore`, and `fabric`) could not compose Nomos decisions over Unix pipes or inspect exposed capabilities mechanically.

## Decision

1. **Unconditional `#![no_std]` with `alloc` Across All Driven Ports (`crates/ports/*`).** Every crate under `crates/ports/` declares `#![no_std]` and `extern crate alloc;` at its crate root (`src/lib.rs`) without `cfg_attr` escape hatches. Error types implement `core::error::Error` and `core::fmt::Display`, async trait return values use `core::future::Future` and `core::pin::Pin`, and heap types come strictly from `alloc`. `cargo xtask check-layers` enforces this invariant with the stable rule code `[port-missing-no-std]` so no operating-system or wire-library type crosses a driven port boundary.
2. **One-to-One Capability Registry Surface Contract (`docs/architecture/capabilities.toml`).** Every `status = "active"` entry in `docs/architecture/capabilities.toml` declares two non-empty fields: `api_surface` (the exported programmatic entry point under `nomos-app`) and `cli_command` (the corresponding `nomos-ctl` subcommand). `cargo xtask capabilities check` rejects any active capability lacking either field with `MISSING [capability-missing-surface]`.
3. **Exhaustive Programmatic Application Facade (`nomos-app::capabilities`).** `nomos-app` exports typed, `serde`-free use-case entry points for all twelve active capabilities while continuing to depend only on `crates/core/` and `crates/ports/` and reusing every single-owner symbol in `nomos-core` without redefinition.
4. **Composable Unix-Pipeable CLI Grammar (`nomos-ctl`).** `nomos-ctl` exposes `nomos-ctl capabilities` for machine-readable self-description of all twelve active capabilities and provides subcommands covering every registered capability. Composable subcommands accept `--input <path|->`, `--output <path|->`, and `--format json|ndjson|text`, defaulting to `json` when standard output is piped and writing diagnostics only to standard error. Domain pipelines return deterministic exit codes: `0` when satisfied or admitted, `2` on CLI usage or JSON parse failure, `3` on domain gate, preflight, variance, or indeterminate rejection (with structured JSON emitted on standard output or `--output`), and `1` on runtime or storage I/O failure. `nomos-ctl halda plan-three-tier --input -` accepts both native Nomos payloads and `Signet` three-tier topology JSON; `nomos-ctl silicon preflight --input -` accepts both native Nomos observations and `Anvil` lockout probe JSON.

```mermaid
flowchart LR
    Core["nomos-core<br/>Single-Owner Domain"] --> Ports["crates/ports/*<br/>#![no_std] + alloc"]
    Core --> App["nomos-app::capabilities<br/>12 Programmatic APIs"]
    Ports --> App
    App --> Ctl["nomos-ctl<br/>stdin JSON to stdout JSON"]
    Reg["capabilities.toml<br/>api_surface + cli_command"] --> Gate["xtask capabilities check<br/>+ check-layers"]
    Ctl --> ExitZero(["Exit 0: Satisfied or Admitted"])
    Ctl --> ExitThree(["Exit 3: Gate Rejection JSON"])
    Ctl --> ExitTwo(["Exit 2: Usage or Parse Error"])
```

## Consequences

- Removing implicit `std` linkage from `crates/ports/*` makes port purity compiler-checked at zero runtime cost and preserves every existing port trait signature across all driven adapters.
- `cargo xtask check-layers` fails closed with `[port-missing-no-std]` if a new or edited port omits `#![no_std]`, and `cargo xtask capabilities check` fails closed with `[capability-missing-surface]` if an active capability omits `api_surface` or `cli_command`.
- Every active capability in `docs/architecture/capabilities.toml` is callable both programmatically from `nomos-app::capabilities` and from shell pipelines via `nomos-ctl`, verified by the black-box oracle suites in `crates/app/nomos-app/tests/capability_facade_oracle.rs` and `crates/bin/nomos-ctl/tests/composable_capability_cli_oracle.rs`.
- Existing `nomos-ctl` commands (`profiles --json`, `budget`, `burst`, `audit`, and `mesh`) keep backward-compatible flags and JSON responses while gaining `mesh derive-ula` and `budget admit` alongside the new capability subcommands.
