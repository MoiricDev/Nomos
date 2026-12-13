# System

## Components

Nomos is the project, the protocol, and the shared model. It is not a daemon. It has four architectural components (spec §2).

```mermaid
flowchart TB
    N["<b>Nomos</b><br/>semantics · protocol · schemas"]
    L["<b>Loom</b><br/>fleet coordinator / compiler"]
    C["<b>Cell</b><br/>node-resident executor"]
    W["<b>Warp</b><br/>dependency &amp; execution graph<br/><i>Loom compiles through it</i>"]
    S["<b>Substrate</b><br/>operating-system boundary<br/><i>Cell operates through it</i>"]

    N --- L
    N --- C
    L --> W
    C --> S
    C --> Stream(["outbound authenticated stream<br/>Cell initiates"]) --> L
```

| Component | Binary or crate | Role |
| --- | --- | --- |
| Loom | `nomos-loom` | Accepts Canon artifacts, tracks Cells, resolves targets, plans, dispatches, and ingests Events as the single fleet coordinator. |
| Cell | `nomos-cell` | Discovers Traits, collects Observations, executes, verifies, and spools Events. Works without Loom. |
| Warp | `nomos-warp` | Compiles Variances and Obligations into a directed acyclic graph (DAG) of Actions. |
| Substrate | `nomos-substrate` and its adapters | Typed operations against the OS, through native APIs instead of shell. |

## The Control Loop

```mermaid
flowchart TB
    Canon[/"Canon artifact<br/>compiled desired intent"/] --> Loom
    Loom["Loom<br/>targeting · planning"] --> Warp["Warp<br/>Action DAG"]
    Warp --> Cell["Cell<br/>validated execution"]
    Cell --> Substrate["Substrate<br/>Linux"]
    Substrate --> Obs(["Observation"])
    Obs --> Traits(["Traits"])
    Obs --> As(["Assessment<br/>Satisfied · Variance · Indeterminate"])
    Traits --> Loom
    As --> Loom

    Cell -.-> Ev[("Event Log<br/>every transition")]
    Loom -.-> Ev
```

A Cell runs the same loop locally, no Loom required:

```mermaid
flowchart LR
    Canon[/"local Canon artifact"/] --> Observe --> Assess["Assess"]
    Assess --> Done(["all Satisfied, no Obligation<br/>converged"])
    Assess --> Ind(["only Indeterminate left<br/>Indeterminate"])
    Assess --> Plan["Variance or Obligation<br/>Warp → Plan"] --> Apply --> Verify --> Observe
```

## Deployment Topology

One Loom, many Cells. Cells connect **outward** to Loom over the IPv6 Unique Local Address (ULA) WireGuard Mesh. Secrets resolve at the point of use through the Cipher port (`age` + Virtual Trusted Platform Module (vTPM) 2.0).

```mermaid
flowchart LR
    subgraph Control["control plane"]
        Loom["nomos-loom<br/>Cells connect outbound over the mesh"]
        WG["WireGuard ULA Mesh<br/>fd59:b69b:eb21::/48"]
        Cipher["Cipher<br/>age + vTPM 2.0"]
    end
    subgraph Hosts["Linux hosts"]
        C1["nomos-cell"]
        C2["nomos-cell"]
        C3["nomos-cell"]
    end
    C1 & C2 & C3 --> WG
    C1 & C2 & C3 --> Loom
    C1 & C2 & C3 --> Cipher
    Loom -.-> F["FabricO11y<br/>receives Nomos Events"]
```

## Place in Moiric

```mermaid
flowchart LR
    F["<b>FabricO11y</b><br/>What is happening?"]
    N["<b>Nomos</b><br/>What should be happening,<br/>and how do we safely get there?"]
    M["<b>Metron</b><br/>Within what boundaries<br/>may computation happen?"]
    N --> E(["operational Events"]) --> F
```

Three independent systems with narrow integration surfaces. Each is useful on its own.
