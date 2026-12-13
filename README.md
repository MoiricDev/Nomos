# Nomos

Every machine in a fleet drifts. Someone edits a config by hand, a package updates, a service stops, or a permission changes. Most tools respond by running scripts over SSH and treating exit code zero as proof of state.

Nomos separates desired state from execution. You author the **Canon** in typed Rust and compile it once into an inert artifact. On each host, Nomos observes reality through native Linux interfaces, measures the **Variance** against the Canon, derives a deterministic **Plan** under safety constraints, applies the changes, and observes again to verify the postcondition. Every transition is written to an append-only Event Log.

## Components

- **Cell (`nomos-cell`).** Node-resident reconciler that observes, plans, applies, and verifies locally, continuing to run when disconnected from the fleet.
- **Loom (`nomos-loom`).** Headless coordinator that accepts Canon artifacts, tracks Cells, manages credential leases, and coordinates fleet rollouts.
- **Control CLI (`nomos-ctl`).** Operator CLI for driving offload workflows, querying state, and inspecting leases.
- **Warp (`nomos-warp`).** Pure dependency-graph planner that turns Variances and Obligations into a deterministic directed acyclic graph (DAG) of Actions.
- **Substrate (`nomos-substrate`).** Operating-system boundary speaking native Linux interfaces (D-Bus, netlink, `systemd`) rather than scraped shell output.

`trace` evaluates the Canon against current Observations and reports planned Actions without mutating the host. `enforce` executes the Plan and verifies the result; running `enforce` on a converged host performs no Actions.

## Scope

Nomos is not a container orchestrator, a general-purpose secrets manager, or a telemetry platform. It exists to describe, inspect, change, and verify Linux host state, locally and across a fleet.

Nomos is part of **Moiric**. FabricO11y observes systems, Nomos controls them, and Metron bounds what computation may do.

## Status

Nomos is under active development on `develop`; tagged releases and their verification scope are recorded in [docs/releases/](docs/releases/). The workspace includes:

- **Masterless Cell (`nomos-cell`):** Static Debian `amd64` binary with `systemd` service and timer units that converges local host state from compiled Canon artifacts.
- **Pure `#![no_std]` Domain (`nomos-core`, `nomos-canon`, `nomos-warp`):** Allocation-bounded kernel state machine, deterministic Canonical Intermediate Representation (IR), `CLOCK_BOOTTIME` stamps, Resource Governor, and offload budget gate.
- **Headless Coordinator (`nomos-loom`) and CLI (`nomos-ctl`):** Pure-IPv6 HTTP and QUIC daemon backed by an SQLite Write-Ahead Log (WAL) store (`nomos-store-sqlite`, `synchronous=FULL`) for leases, offload records, and telemetry.
- **Offload, Mesh, and Secrets Adapters:** Pure-IPv6 Google Cloud Platform (GCP) Spot offload (`nomos-cloud-gcp`), kernel WireGuard Unique Local Address (ULA) mesh over netlink (`nomos-mesh-wireguard`), and local `age` plus Virtual Trusted Platform Module (vTPM) 2.0 secrets (`nomos-cipher-age-vtpm`).
- **NixOS Modules (`nix/modules/`):** Flake-exported `services.nomos` modules (`base-ipv6`, `wireguard-wg0`, `nomos-mesh`, `secrets`, `deadman-rollback`, `nomos-cell`, `nomos-loom`, `binary-cache`) with RFC 3849 and RFC 4193 IPv6 defaults.

## Documentation

- [Operator guide](docs/operator-guide.md): install the Cell or headless Loom, configure NixOS modules, author a Canon, and run it
- [Project specification](docs/PROJECT-SPEC.md): the model, semantics, and safety invariants
- [Architecture](docs/architecture/): system topology, hexagon layers, and runtime execution
- [Formal](docs/formal/): algorithms, complexity bounds, and safety invariants
- [Decision records](docs/adr/): architectural decision records (ADRs)

## Contributing

Contributions are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md). Report security issues privately, as described in [SECURITY.md](SECURITY.md).

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
