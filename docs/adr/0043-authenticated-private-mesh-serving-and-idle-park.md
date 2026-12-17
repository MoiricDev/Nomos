# ADR 0043: Authenticated Private-Mesh Serving Admission and Idle-Park Service

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

Serving local inference endpoints on an edge Graphics Processing Unit (GPU) node introduces two operational hazards that prior silicon governors do not enforce ([ADR 0039](0039-halda-placement-silicon-governor-and-debloat.md), [ADR 0041](0041-post-von-neumann-silicon-governor-and-cold-slab-admission.md), [ADR 0042](0042-many-body-silicon-interference-and-three-pipe-admission.md)). First, binding an inference listener to a wildcard address (`0.0.0.0` or `::`), an unapproved Local Area Network (LAN) subnet such as `192.168.0.0/16`, or a public unicast address exposes unauthenticated model execution beyond the encrypted mesh boundary. Passing a bearer token on process command-line arguments leaks that secret through `/proc/<pid>/cmdline` to any local process, and storing a bearer token file with group or world permission bits permits unauthorized local reads.

Second, keeping a model resident in Video Random Access Memory (VRAM) and holding performance frequency locks while the endpoint is idle starves interactive workstation tasks and elevates thermal draw. An admitted edge serving endpoint requires a bounded idle model-unload window (`30..=3600` seconds) and sufficient free VRAM headroom (`>= 256 MiB`, or zero parked VRAM usage in local loopback mode). The host service also enables lazy device-module loading (`CUDA_MODULE_LOADING=LAZY`), caps allocator arenas (`MALLOC_ARENA_MAX=1`), and resets GPU clocks and Energy Performance Preference (EPP) on stop.

## Decision

1. **Pure `#![no_std]` Mesh Endpoint Admission (`nomos-core::governor::silicon::MeshEndpointAdmission`).** Add `BindAddressClass`, `classify_bind_address`, `MeshEndpointObservation`, `MeshEndpointRejectReason`, `MeshEndpointAdmissionReport`, and `MeshEndpointAdmission::evaluate` in `nomos-core::governor::silicon` executing in $O(1)$ time and $O(1)$ auxiliary stack space with zero heap allocations. Address classification maps Internet Protocol version 4 (IPv4) and Internet Protocol version 6 (IPv6) literals as follows:
   - **Wildcard and unapproved exposure.** Wildcard listeners (`0.0.0.0`, `::`) and unapproved LAN or public unicast addresses (including `192.168.0.0/16` and any address outside loopback and the approved encrypted mesh ranges) return `Assessment::Variance(Variance::Broken)` (`admitted = false`) unconditionally.
   - **Loopback local mode.** Loopback addresses (`127.0.0.0/8`, `::1`) admit when `token_passed_via_cli_argv` is not `Some(true)`, `idle_unload_secs` lies in `30..=3600`, and either `vram_free_mib >= 256` or `parked_vram_used_mib == 0`.
   - **Private encrypted mesh mode.** Encrypted mesh addresses in Tailscale or WireGuard Carrier-Grade Network Address Translation (CGNAT) space (`100.64.0.0/10`), WireGuard Unique Local Address (ULA) space (`fc00::/7`), or the point-to-point link subnet (`10.77.0.0/24`) admit only when `credential_mode_octal` is strictly `0o400` or `0o600` (zero group, other, execute, or special permission bits), `token_entropy_bytes >= 32`, `token_passed_via_cli_argv == Some(false)` (`Some(true)` returns `Assessment::Variance(Variance::Broken)`), `idle_unload_secs` lies in `30..=3600`, and `vram_free_mib >= 256`.
   - **Invariant N13 preservation.** Missing required telemetry (`None`) returns `Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))` (`admitted = false`), never `Variance`.
2. **One-to-One Capability Registration, Application Facade, and Composable CLI.** Register `mesh-endpoint-admission` (`SM-GOVERNOR-007`) as the eighteenth active capability in `docs/architecture/capabilities.toml` with single-owner symbol `nomos-core::governor::silicon::MeshEndpointAdmission`, `api_surface`, `cli_command`, and `forbid_redefinition` rules. Export `evaluate_mesh_endpoint_admission` in `nomos-app::capabilities`. Expose `nomos-ctl silicon admit-mesh-endpoint` with strict fail-closed JavaScript Object Notation (JSON) object, key, type, duplicate-key, and negative-zero validation, canonical CLI flag handling, and deterministic exit codes (`0` admitted, `2` usage or JSON parse error, `3` domain rejection with `0` bytes on `stderr`), updating `nomos-ctl capabilities` to eighteen entries in parity with `docs/architecture/capabilities.toml`.
3. **Declarative NixOS Edge Serving Module (`nix/modules/acumen-edge-service.nix`).** Export `nixosModules.acumen-edge-service` in `flake.nix` defining `services.nomos.acumenEdge`. Evaluation assertions reject wildcard and unapproved bind addresses, require `bearerTokenFile` (outside `/tmp` and `/dev/shm`) for private encrypted mesh binds, and reject secret-bearing CLI arguments in `extraArgs`. The systemd unit injects secrets exclusively through `LoadCredential=acumen_bearer_token:<path>`, sets `CUDA_MODULE_LOADING=LAZY` and `MALLOC_ARENA_MAX=1`, passes `--idle-unload-secs`, and runs `ExecStopPost` to invoke `nvidia-smi -rgc` and restore `amd-pstate-epp` to `balance_performance`.

```mermaid
flowchart LR
    Obs["Bind IP, Credential Mode, Entropy, CLI Argv, Idle Window, VRAM"] --> Eval["MeshEndpointAdmission::evaluate"]
    Eval --> BadBindLbl(["Wildcard or Unapproved LAN/Public"]) --> Broken["Variance::Broken (Exit 3)"]
    Eval --> ArgvLbl(["Token Passed via CLI Argv"]) --> Broken
    Eval --> MissLbl(["Missing Required Telemetry"]) --> Indet["Assessment::Indeterminate (Exit 3)"]
    Eval --> VarLbl(["Unsafe Mode, Entropy < 32, Idle Outside 30..=3600, or VRAM < 256"]) --> Var["Variance (Exit 3)"]
    Eval --> OkLbl(["Loopback or Authenticated Mesh Ready"]) --> Sat["Assessment::Satisfied (Exit 0)"]
```

## Consequences

- `nomos-core::governor::silicon::MeshEndpointAdmission` is the single owner of `mesh-endpoint-admission`, reusing `Assessment`, `Reason`, `Variance`, `MetadataField`, and `CollectionFailure`, and anchored by `SM-GOVERNOR-007`.
- All six port crates under `crates/ports/*` and all adapters under `crates/adapters/*` remain untouched.
- `nomos-ctl capabilities --format json` reports all eighteen active capabilities in parity with `docs/architecture/capabilities.toml`.
- Edge NixOS hosts inherit compile-time bind and credential-injection assertions plus deterministic GPU and EPP stop-post reset via `services.nomos.acumenEdge`.
