# ADR 0038: Sovereign Service and Observability Seam

- **Status:** Accepted
- **Date:** 2026-12-15

## Context

Host deployments that run an inference engine alongside an external observability collector and a domain control plane require a narrow, deterministic infrastructure boundary. Without an explicit seam contract, service modules drift toward ad-hoc Unix Domain Socket (UDS) paths under ephemeral directories such as `/tmp` or `/dev/shm`, bind development listeners to wildcard network interfaces, or start downstream units before upstream sockets exist. Worse, conflating a failed socket probe with an absent service violates invariant N13 by turning unknown evidence into a provisioning mutation.

Nomos owns host-state convergence, systemd slice placement, and socket-boundary validation. Cognitive Large Language Model (LLM) warrant evaluation, prompt routing, and inference-time reasoning live outside Nomos in external service binaries.

## Decision

Introduce a pure `#![no_std]`, `#![forbid(unsafe_code)]`, panic-free seam validator and wiring planner in `nomos-core::dataplane::seam` (re-exported from `nomos-core::dataplane`) covering three sovereign service roles: `Spindle` (hosted inside `fabrico11y.slice`), `Acumen`, and `HexCore`.

```mermaid
flowchart LR
    Obs["Endpoint Observations"] --> Assess{"assess_sovereign_service_seam"}
    Assess --> IndetLabel(["ProbeFailed or Missing Required Role"]) --> Indet["Indeterminate (No Mutation)"]
    Assess --> ViolLabel(["Count, Duplicate, Ephemeral Path, or Non-Loopback"]) --> Viol["Variance (BoundaryViolation)"]
    Assess --> AbsLabel(["Absent Endpoint"]) --> Plan["plan_sovereign_seam_wiring"]
    Plan --> Order["Spindle -> Acumen -> HexCore"]
    Assess --> SatLabel(["All Probes Reachable"]) --> Sat["Satisfied (Empty Plan)"]
```

The seam enforces four invariants:

1. **Boundary Capacity and Uniqueness.** Accept at most `MAX_SEAM_ENDPOINTS` (`8`) observations (`SeamEndpointObservation`) and reject duplicate `SovereignServiceRole` entries with `SeamVarianceReason::InvalidEndpointCount` or `SeamVarianceReason::DuplicateRole`.
2. **Epistemic Safety (N4 and N13).** Any observation reporting `SocketProbeStatus::ProbeFailed` yields `SovereignSeamAssessment::Indeterminate(SeamIndeterminateReason::ProbeFailed(role))`, never `Variance`. Missing `Spindle` or `Acumen` observations yield `SovereignSeamAssessment::Indeterminate(SeamIndeterminateReason::MissingRequiredObservation(role))` so partial telemetry never triggers premature provisioning.
3. **Static Path and Loopback Hygiene (N12).** Socket paths must be non-empty, absolute, and outside ephemeral mounts (`/tmp`, `/tmp/*`, `/dev/shm`, `/dev/shm/*`); violations return `SeamVarianceReason::EphemeralOrInvalidSocketPath(role)`. Optional development ingress addresses (`dev_ingress_addr`) must be strictly loopback (`127.0.0.1`, `::1`, `[::1]`, `127.0.0.1:<digits>`, or `[::1]:<digits>`); any other address returns `SeamVarianceReason::NonLoopbackDevIngress(role)`.
4. **Canonical Dependency Ordering.** When all static checks pass and one or more endpoints report `SocketProbeStatus::Absent`, `plan_sovereign_seam_wiring` emits `SeamWiringPlan` actions in strict `Spindle -> Acumen -> HexCore` order (`ProvisionSpindle`, `ProvisionAcumen`, `WireHexCore`) regardless of observation slice order. Any non-absent `Variance` returns `Err(SeamPlanError::BoundaryViolation(reason))`, and any `Indeterminate` assessment returns `Err(SeamPlanError::Indeterminate(reason))`.

Nomos manages only unit placement, socket readiness, and wiring order across this seam. No cognitive LLM warrant logic, model weights, or inference scoring lives in Nomos.

## Consequences

- `nomos-core::dataplane::seam` is the single owner of the `sovereign-service-seam` capability, anchored by `SM-DATAPLANE-010` (preserving `Indeterminate` on `ProbeFailed` and missing required roles, plus canonical `Spindle -> Acumen -> HexCore` wiring order) and `SM-DATAPLANE-011` (rejecting ephemeral socket paths, non-loopback development ingress, duplicate roles, and over-capacity slices).
- Both `assess_sovereign_service_seam` and `plan_sovereign_seam_wiring` execute in $O(E)$ time over $E \le 8$ observations with $O(1)$ auxiliary space and zero heap allocations.
- No new crates, ports, or external dependencies are introduced; downstream NixOS service modules consume the same socket-path and loopback constraints at deployment time.
