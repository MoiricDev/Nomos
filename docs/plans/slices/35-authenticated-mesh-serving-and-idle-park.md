# Slice 35: Authenticated Private-Mesh Serving and Idle-Park Service

## Goal

Deliver a pure `#![no_std]` zero-allocation serving endpoint admission guard in `nomos-core` and a matching declarative NixOS service module ([ADR 0043](../../adr/0043-authenticated-private-mesh-serving-and-idle-park.md)). `MeshEndpointAdmission` classifies Internet Protocol version 4 (IPv4) and Internet Protocol version 6 (IPv6) bind addresses, rejecting wildcard (`0.0.0.0`, `::`) and unapproved Local Area Network (LAN) or public unicast listeners (`192.168.0.0/16`, public unicast) as `Assessment::Variance(Variance::Broken)`. Loopback listeners (`127.0.0.0/8`, `::1`) admit when `idle_unload_secs` lies in `30..=3600` and either `vram_free_mib >= 256` or `parked_vram_used_mib == 0`. Private encrypted mesh listeners (`100.64.0.0/10`, `fc00::/7`, `10.77.0.0/24`) admit only when `credential_mode_octal` is `0o400` or `0o600`, `token_entropy_bytes >= 32`, `token_passed_via_cli_argv` is `false` (`true` returns `Variance::Broken`), `idle_unload_secs` lies in `30..=3600`, and `vram_free_mib >= 256`, while missing telemetry returns `Assessment::Indeterminate` (N13). Wire the guard through `nomos-app::capabilities`, `nomos-ctl silicon admit-mesh-endpoint` with eighteen-capability manifest parity, and `nix/modules/acumen-edge-service.nix`.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core (`crates/core/`) | `nomos-core::governor::silicon` | Add `MeshEndpointAdmission`, `BindAddressClass`, `classify_bind_address`, `MeshEndpointObservation`, `MeshEndpointRejectReason`, and `MeshEndpointAdmissionReport` |
| Port (`crates/ports/`) | untouched | Keep all six port crates unconditionally `#![no_std]` |
| App (`crates/app/`) | `nomos-app::capabilities` | Export `evaluate_mesh_endpoint_admission` |
| Adapter (`crates/adapters/`) | untouched | No adapter changes |
| Bin (`crates/bin/`) | `nomos-ctl` | Add `silicon admit-mesh-endpoint` and update `nomos-ctl capabilities` to eighteen entries |
| Nix (`nix/`, `flake.nix`) | `nix/modules/acumen-edge-service.nix`, `flake.nix` | Add `services.nomos.acumenEdge` with `LoadCredential`, bind assertions, `CUDA_MODULE_LOADING=LAZY`, `MALLOC_ARENA_MAX=1`, `--idle-unload-secs`, and `ExecStopPost` reset |

## Reuses

- `Assessment`, `Reason`, `Variance`, `MetadataField`, and `CollectionFailure` in `nomos-core`.
- `nomos-core::governor::silicon` silicon governor vocabulary and re-export structure.
- `nomos-ctl::io` strict duplicate-key and negative-zero JavaScript Object Notation (JSON) stream helpers and `nomos-ctl` CLI flag guards.

## Owns

- `mesh-endpoint-admission` (`nomos-core::governor::silicon::MeshEndpointAdmission`), anchored by `SM-GOVERNOR-007`.
- `services.nomos.acumenEdge` (`nix/modules/acumen-edge-service.nix`).

## Oracle

- `mesh_endpoint_admission_and_idle_park_oracle` (`SM-GOVERNOR-007`, N12) in `crates/core/nomos-core/tests/halda_and_silicon_governor_oracle.rs`.
- Black-box facade and composable CLI integration suites in `crates/app/nomos-app/tests/capability_facade_oracle.rs` and `crates/bin/nomos-ctl/tests/composable_capability_cli_oracle.rs`.
- Deterministic zero-allocation fuzz harness and committed seed corpus for `mesh-endpoint-admission` in `crates/bin/nomos-xtask/src/fuzz.rs` and `verification/fuzz/mesh-endpoint-admission/`.
- NixOS module evaluation assertions verified via `nix eval` across valid and rejected `services.nomos.acumenEdge` configurations.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `nomos_core::governor::silicon::classify_bind_address` | $O(1)$ | $O(1)$ | yes | proof and zero-alloc `#![no_std]` stack execution |
| `nomos_core::governor::silicon::MeshEndpointAdmission::evaluate` | $O(1)$ | $O(1)$ | yes | proof and zero-alloc `#![no_std]` fuzz ceiling (`0` allocs) |
| `nomos_app::capabilities::evaluate_mesh_endpoint_admission` | $O(1)$ | $O(1)$ | no | direct delegation proof |

## ADRs and Trust-Boundary Commits

- [ADR 0043](../../adr/0043-authenticated-private-mesh-serving-and-idle-park.md) (`Trust-Boundary: specification`).
- Frozen black-box oracle, semantic-mutant `SM-GOVERNOR-007`, and `mesh-endpoint-admission` fuzz corpus commit (`Trust-Boundary: verifier`).
- Inside-out implementation commits for `nomos-core`, `nomos-app`, `nomos-ctl`, and `nix` (`[implementation]`).
- Clean-tree verification receipt commit (`Trust-Boundary: verifier`).

## Deletes

None.

## Depends On

- [ADR 0039](../../adr/0039-halda-placement-silicon-governor-and-debloat.md), [ADR 0040](../../adr/0040-no-std-ports-and-composable-capability-cli.md), [ADR 0041](../../adr/0041-post-von-neumann-silicon-governor-and-cold-slab-admission.md), and [ADR 0042](../../adr/0042-many-body-silicon-interference-and-three-pipe-admission.md).

## Unchecked

- Live systemd `LoadCredential` execution, `nvidia-smi -rgc` hardware reset, and live `amd-pstate-epp` sysfs writes on `g15-01` require a booted NixOS host with an NVIDIA Graphics Processing Unit (GPU) and are outside pure core admission and offline NixOS evaluation checks.
- Root-only Debian container semantic mutants run in CI rather than locally.
