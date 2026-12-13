# Hexagon: Ports and Adapters

Nomos is a hexagonal Rust workspace. The domain sits at the center and knows nothing about Linux, storage engines, cloud APIs, or network transports. It defines what a Canon is and what convergence means.

```mermaid
flowchart TB
    subgraph bin["bin/ · driving adapters &amp; composition roots"]
        cell["nomos-cell"]
        loom["nomos-loom"]
        ctl["nomos-ctl"]
        worker["nomos-offload-worker"]
        xtask["nomos-xtask<br/>tooling, no workspace edges"]
    end
    subgraph app["app/ · use cases"]
        napp["nomos-app"]
    end
    subgraph core["core/ · domain"]
        ncore["nomos-core"]
        canon["nomos-canon"]
        warp["nomos-warp"]
    end
    subgraph ports["ports/ · driven ports"]
        psub["nomos-substrate"]
        pstore["nomos-store"]
        pcip["nomos-cipher"]
        pmesh["nomos-mesh"]
        pproto["nomos-protocol"]
        pcloud["nomos-cloud"]
    end
    subgraph adapters["adapters/ · driven adapters"]
        alinux["nomos-substrate-linux"]
        amock["nomos-substrate-mock"]
        astorfs["nomos-store-fs"]
        astorsq["nomos-store-sqlite"]
        aage["nomos-cipher-age-vtpm"]
        awg["nomos-mesh-wireguard"]
        aquic["nomos-protocol-quic"]
        agcp["nomos-cloud-gcp"]
    end

    cell & loom & ctl & worker --> napp
    napp --> core
    napp --> ports
    ports --> ncore
    canon & warp --> ncore
    alinux & amock -.-> psub
    astorfs & astorsq -.-> pstore
    aage -.-> pcip
    awg -.-> pmesh
    aquic -.-> pproto
    agcp -.-> pcloud
    cell --> alinux & astorfs
    loom --> astorfs & aage & awg & aquic & agcp
    ctl --> alinux & astorsq & agcp
    worker --> agcp
```

Solid arrows are Cargo dependencies. Dotted arrows mean "implements". Every arrow points toward the domain.

## Layout

| Layer | Path | Crates |
| --- | --- | --- |
| Domain | `crates/core/` | `nomos-core`, `nomos-canon`, `nomos-warp` |
| Driven ports | `crates/ports/` | `nomos-substrate`, `nomos-store`, `nomos-cipher`, `nomos-mesh`, `nomos-protocol`, `nomos-cloud` |
| Application | `crates/app/` | `nomos-app` |
| Driven adapters | `crates/adapters/` | `nomos-substrate-linux`, `nomos-substrate-mock`, `nomos-store-fs`, `nomos-store-sqlite`, `nomos-cipher-age-vtpm`, `nomos-mesh-wireguard`, `nomos-protocol-quic`, `nomos-cloud-gcp` |
| Driving adapters and composition roots | `crates/bin/` | `nomos-cell`, `nomos-loom`, `nomos-ctl`, `nomos-offload-worker`, and the tooling crate `nomos-xtask` ([ADR 0003](../adr/0003-xtask-tooling-crate.md)) |

## Dependency Rule

Dependencies point inward. [ADR 0000](../adr/0000-foundations.md) records the decision.

1. `nomos-core` depends on no workspace crate.
2. Domain services (`nomos-canon`, `nomos-warp`) depend only on `nomos-core`.
3. Port crates depend only on `nomos-core`.
4. `nomos-app` depends on the domain and the ports, **never on adapters**.
5. An adapter depends on `nomos-core` and on **exactly one port**, the one it implements.
6. Only the binaries in `crates/bin/` depend on adapters. They are the only place concrete adapters meet ports.
7. `nomos-xtask` depends on no workspace crate and nothing depends on it. It is invoked as `cargo xtask` and never linked.

`cargo xtask check-layers` enforces rules 1 to 7 over both the declared and the resolved dependency graphs, and CI runs it. Three details are policy, not inference: an adapter implements the port whose name prefixes its own, nothing depends on a `bin/` crate, and dev and build dependencies are held to the same rules as normal ones. Each violation names its rule, both packages, both layers, and the dependency kind.

## Ownership

Layers own semantics, not only code ([ADR 0006](../adr/0006-kernel-contract.md)). The table says who may decide what.

| Layer | Owns | Must not own |
| --- | --- | --- |
| Core | Conditions, evidence interpretation, Assessments, Obligations, transition rules | Filesystem access, clock reads, network access |
| Canon | Construction, validation, normalization, Canonical IR encoding and decoding | Host mutation, undeclared host inspection |
| Warp | Graph validation, activation, readiness, conflict-aware selection | Starting tasks, calling the operating system |
| Application | Running use cases, recording intent, invoking ports, feeding results back | Linux- or cloud-provider-specific detail |
| Ports | Typed requests, Observations, effect receipts, durability contracts | Transport or OS-library types leaking through |
| Adapters | Obtaining evidence and performing concrete operations | A second implementation of assessment or planning |

The kernel is one function, $\mathrm{step}(\mathit{KernelSnapshot}, \mathit{Input}) = \mathit{Decision}$, run by the application in production and by the deterministic simulator in tests. The mock backend supplies Observations and effect receipts to the same function Linux does; it never supplies an interpretation.

## Ports and Their Adapters

| Port | Concept | Adapters |
| --- | --- | --- |
| `nomos-substrate` | Operating-system evidence and effects: `observe` and `apply` | `linux` (Debian reference), `mock` (deterministic, first-class) |
| `nomos-cipher` | Secret-reference resolution, data-driven policy, and virtual Trusted Platform Module (vTPM) posture | `age-vtpm` (`age` X25519 + vTPM 2.0) |
| `nomos-mesh` | Pure-IPv6 Unique Local Address (ULA) control-network enrollment, identity, and reachability | `wireguard` (kernel WireGuard over netlink) |
| `nomos-store` | Event Log, leases, offload ledger, and materialized state | `fs` (local content store and append-only journal), `sqlite` (Write-Ahead Log (WAL) with `synchronous=FULL`) |
| `nomos-protocol` | Loom ↔ Cell control protocol | `quic` (`quinn` Ed25519 SHA-256 pinned remote procedure call (RPC) and datagrams) |
| `nomos-cloud` | Config-driven cloud topology, auth posture, and Spot Batch orchestration | `gcp` (pure-IPv6 Google Cloud Platform (GCP) HTTP JSON and long-running operation (LRO) driver) |

Adapter crates are named `nomos-<port>-<technology>`.
