# ADR 0000: Foundations, Hexagonal Layout, and Pinned Toolchain

- **Status.** Accepted
- **Date.** 2026-09-27

## Context

Nomos must run the same reconciliation logic against real Linux, a deterministic mock, and backends nobody has written yet. It must integrate secret stores, network control planes, storage engines, and transports without dragging those products into its core model (spec §9, §53, and §55 Phase 6).

Its central promises are determinism (N12) and reproducible behavior under test. The toolchain that builds it is part of that promise.

## Decision

### 1. Hexagonal Architecture

The domain sits at the center. Everything external is reached through a port and implemented by an adapter.

### 2. The Directory Layout Mirrors the Hexagon

```mermaid
flowchart LR
    root["nomos/"]
    root --> crates["crates/"]
    root --> docs["docs/"]
    root --> formal["formal/tla/<br/>machine-checked TLA+ models"]
    root --> tests["tests/<br/>integration · failure · fixtures"]
    root --> meta["README · LICENSE · CONTRIBUTING<br/>SECURITY · AGENTS"]

    crates --> core["core/<br/>domain model and pure domain services"]
    crates --> ports["ports/<br/>driven-port contracts, one crate per port"]
    crates --> app["app/<br/>application use cases; driving ports"]
    crates --> adapters["adapters/<br/>driven adapters: nomos-&lt;port&gt;-&lt;technology&gt;"]
    crates --> bin["bin/<br/>driving adapters and composition roots"]

    docs --> arch["architecture/<br/>system, hexagon, runtime views"]
    docs --> fdocs["formal/<br/>algorithms, invariants, proof sketches"]
    docs --> adr["adr/<br/>architecture decision records"]
    docs --> prose["style/<br/>prose specification and linting"]
```

A crate's layer is visible from its path. Every new crate belongs in exactly one of these directories.

### 3. Dependencies Point Inward

1. `core/nomos-core` depends on no workspace crate.
2. Other `core/` crates depend only on `core/` crates.
3. `ports/` crates depend only on `core/`.
4. `app/` depends on `core/` and `ports/`, never on `adapters/`.
5. An `adapters/` crate depends on `core/` and on exactly the one port it implements.
6. Only `bin/` crates depend on `adapters/`. They are the only place adapters are wired to ports.

The `Cargo.toml` manifests encode these edges. The build checks the edges that exist; it does not check that a new edge is allowed (amended 2026-09-28, see Consequences).

### 4. Rust Is Pinned to 1.101.0

- `rust-toolchain.toml` pins `channel = "1.101.0"` with `rustfmt` and `clippy`.
- The workspace declares `rust-version = "1.101.0"`.
- CI installs the same version explicitly.
- The edition is 2024.

Upgrades are deliberate: one change updates all three places and records why (originally 1.98.1, amended 2026-11-21, 2026-12-12, and 2026-12-29, see Consequences). A pinned toolchain keeps `clippy -D warnings` and formatting stable, and a new compiler release cannot quietly change the build.

## Consequences

- Trace, Enforce, and the property tests run against `nomos-substrate-mock` with no OS access.
- Replacing a technology (Vault, Headscale, a storage engine, a transport) touches one adapter crate.
- There are more crates than a flat layout would need. That is the price of boundaries the compiler enforces, and it is worth paying.
- Contributors need rustup. The pinned toolchain then installs itself.
- **Amended 2026-09-28.** The manifests express the edges that exist today. Nothing stops a future manifest from adding a forbidden one, and `cargo check` would accept it. The rule therefore needs a policy check over `cargo metadata`, covering feature and target-specific dependencies as well as plain ones. It exists as `cargo xtask check-layers` ([ADR 0003](0003-xtask-tooling-crate.md)), which checks the declared graph, so a forbidden edge behind an inactive feature is caught, and the resolved graph under each supported feature set and target, so the paths real builds see are caught. Declared dependencies are matched by package name, so an alias does not hide one. The check makes three policy points explicit: an adapter implements the port whose name prefixes its own and depends on no other port; nothing depends on a `bin/` crate, which keeps composition roots and the `nomos-xtask` tooling crate out of the production graph; and dev and build dependencies follow the same rule as normal ones, with no exemptions. Its fixtures under `tests/fixtures/layer-policy/` include an allowed workspace, so the check cannot pass by rejecting everything.
- **Amended 2026-11-21.** Uplifted the pinned Rust toolchain from 1.98.1 to 1.100.0 across `rust-toolchain.toml`, `Cargo.toml`, and CI so the workspace tracks the active 1.100.x release line under a single synchronized pin.
- **Amended 2026-12-12.** Uplifted the pinned Rust toolchain from 1.100.0 to 1.100.1 across `rust-toolchain.toml`, `Cargo.toml`, and CI.
- **Amended 2026-12-29.** Uplifted the pinned Rust toolchain from 1.100.1 to 1.101.0 across `rust-toolchain.toml`, `Cargo.toml`, CI, and the in-tree Nix flake toolchain builder.
