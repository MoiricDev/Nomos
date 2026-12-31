# ADR 0045: WireGuard Overlay Cutover and Milieu Sovereign Seam

- **Status:** Accepted
- **Date:** 2026-12-31

## Context

Earlier placement and serving decisions retained transitional Tailscale identifiers alongside the kernel WireGuard Unique Local Address (ULA) overlay `wg-nomos` ([ADR 0029](0029-kernel-wireguard-ipv6-mesh.md), [ADR 0038](0038-sovereign-service-and-observability-seam.md), [ADR 0039](0039-halda-placement-silicon-governor-and-debloat.md), [ADR 0043](0043-authenticated-private-mesh-serving-and-idle-park.md)). Specifically, `nomos-core::dataplane::halda` named its encrypted mesh interconnect variant `HaldaLinkKind::TailscaleOverlay`, and `nomos-core::governor::silicon::MeshEndpointAdmission` together with `nix/modules/acumen-edge-service.nix` admitted Carrier-Grade Network Address Translation (CGNAT) addresses (`100.64.0.0/10`) as private encrypted mesh listeners. Keeping `100.64.0.0/10` admitted after retiring Tailscale risks accepting traffic on shared Internet Service Provider (ISP) CGNAT interfaces that are not bound to `wg-nomos`.

In addition, the sovereign service seam (`nomos-core::dataplane::seam` and `nix/modules/nomos-sovereign-seam.nix`) wired `Spindle`, `Acumen`, and `HexCore`, but stopped short of `Milieu`, the stateless loopback Hypertext Transfer Protocol (HTTP) and Server-Sent Events (SSE) operator gateway that connects downstream of the `HexCore` Unix Domain Socket (UDS) behind a Transport Layer Security (TLS) ingress proxy. Without declarative seam ownership, host deployments can misorder `Milieu` ahead of `HexCore`, place control sockets under `/tmp` or `/dev/shm`, bind `Milieu` to non-loopback interfaces, or configure legacy `.ts.net` origins.

## Decision

1. **Retire Tailscale Identifiers and CGNAT Admission (`nomos-core::dataplane::halda`, `nomos-core::governor::silicon`).** Rename `HaldaLinkKind::TailscaleOverlay` to `HaldaLinkKind::WireGuardOverlay` (accepted on the command line as `"wireguard_overlay"`, rejecting `"tailscale_overlay"`). Narrow `classify_bind_address` and `services.nomos.acumenEdge.bindAddress` so `BindAddressClass::PrivateEncryptedMesh` admits only RFC 4193 IPv6 ULA space (`fc00::/7`, covering `fd4e:6f6d:6f73::/48` on `wg-nomos`) and the point-to-point WireGuard subnet (`10.77.0.0/24`). Addresses in `100.64.0.0/10` (and IPv4-mapped `::ffff:100.64.0.0/10`) now classify as `BindAddressClass::UnapprovedExposure` and return `Assessment::Variance(Variance::Broken)`.
2. **Extend Sovereign Service Seam with `Milieu` (`nomos-core::dataplane::seam`, `nomos-ctl seam plan`).** Add `SovereignServiceRole::Milieu` (`"milieu"`) and `SeamActionKind::WireMilieu` (`"WireMilieu"`). Both `assess_sovereign_service_seam` and `plan_sovereign_seam_wiring` continue to execute in $O(E)$ time over $E \le 8$ endpoint observations with $O(1)$ auxiliary stack space and zero heap allocations, enforcing non-ephemeral UDS path hygiene and loopback-only ingress (`127.0.0.1` or `::1`) across all four roles while emitting actions in canonical `Spindle -> Acumen -> HexCore -> Milieu` dependency order.
3. **Wire `HexCore` UDS and `Milieu` Gateway in `nix/modules/nomos-sovereign-seam.nix`.** Add `services.nomos.sovereignSeam.hexcore.socketPath` (default `"/run/hexcore/daemon.sock"`) and `services.nomos.sovereignSeam.milieu` (`package`, loopback-only `bindAddress` and `port`, `controlSocketPath` outside `/tmp` and `/dev/shm`, `allowHosts`, and `publicOrigin`). Evaluation assertions reject non-loopback `Milieu` binds, ephemeral socket paths, and legacy `.ts.net` hostnames or origins, while ordering `nomos-milieu-gateway.service` strictly after `nomos-spindle.service` and `nomos-hexcore.service`.

```mermaid
flowchart LR
    Spindle["ProvisionSpindle (/run/spindle/spindle.sock)"] --> L1(["UDS Telemetry Custody"]) --> Acumen["ProvisionAcumen (/run/acumen/acumen.sock)"]
    Acumen --> L2(["UDS Inference Port"]) --> HexCore["WireHexCore (/run/hexcore/daemon.sock)"]
    HexCore --> L3(["hexcore-protocol v1 UDS"]) --> Milieu["WireMilieu (127.0.0.1:7420 behind wg-nomos / TLS Edge)"]
```

## Consequences

- `HaldaLinkKind::WireGuardOverlay` replaces `TailscaleOverlay`, and `100.64.0.0/10` is rejected across both `MeshEndpointAdmission::evaluate` (`SM-GOVERNOR-007`) and `services.nomos.acumenEdge`.
- `nomos-core::dataplane::seam` remains the single owner of `sovereign-service-seam` (`SM-DATAPLANE-010`, `SM-DATAPLANE-011`), now ordering `Spindle -> Acumen -> HexCore -> Milieu` in $O(E)$ time and $O(1)$ stack space.
- All six port crates under `crates/ports/*` and all adapters under `crates/adapters/*` remain untouched.
