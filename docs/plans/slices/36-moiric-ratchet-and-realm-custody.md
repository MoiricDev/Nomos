# Slice 36: Moiric Promotion Ratchet and Public Realms Custody

## Goal

Deliver a pure `#![no_std]` zero-allocation promotion ratchet and public Realms custody guard in `nomos-core` and a matching declarative NixOS public reader service module ([ADR 0044](../../adr/0044-moiric-ratchet-and-realm-custody.md)). `MoiricRatchetAndRealmCustody` enforces candidate promotion guardrails (`eval_nll_delta_micro_nats <= 500`, `vram_free_serving_mib >= 500`, `vram_idle_parked_mib == 0`, `unpinned_power_verified == true`, and `50` basis-point non-regression or monotonic improvement across `ns_per_tok` and `dual_rail_uj_per_task`) alongside public-internet Realms custody (`private_vault_fds_open == 0`, `public_db_readonly == true`, `mutation_routes_enabled == false`, and `public_to_private_citations == 0`). Violations fail closed as `Assessment::Variance(Variance::Broken)`, and missing telemetry returns `Assessment::Indeterminate` (N13). Wire the guard through `nomos-app::capabilities`, `nomos-ctl silicon admit-ratchet-promotion` with nineteen-capability manifest parity and pre-open non-regular input rejection, and `nix/modules/realms-public-reader.nix`.

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core (`crates/core/`) | `nomos-core::governor::silicon` | Add `MoiricRatchetAndRealmCustody`, `RealmExposureScope`, `MoiricRatchetCustodyObservation`, `MoiricRatchetRejectReason`, and `MoiricRatchetCustodyReport` |
| Port (`crates/ports/`) | untouched | Keep all six port crates unconditionally `#![no_std]` |
| App (`crates/app/`) | `nomos-app::capabilities` | Export `evaluate_moiric_ratchet_custody` |
| Adapter (`crates/adapters/`) | untouched | No adapter changes |
| Bin (`crates/bin/`) | `nomos-ctl` | Add `silicon admit-ratchet-promotion`, harden `io::read_input_json` with pre-open non-regular path rejection, and update `nomos-ctl capabilities` to nineteen entries |
| Nix (`nix/`, `flake.nix`) | `nix/modules/realms-public-reader.nix`, `flake.nix` | Add `services.nomos.realmsPublicReader` with `DynamicUser`, `ReadOnlyPaths`, `InaccessiblePaths`, and path/flag hardening assertions |

## Reuses

- `Assessment`, `Reason`, `Variance`, and `CollectionFailure` in `nomos-core`.
- `nomos-core::governor::silicon` silicon governor vocabulary and re-export structure.
- `nomos-ctl::io` bounded `16` mebibyte strict JavaScript Object Notation (JSON) input helpers and `nomos-ctl` command-line flag guards.

## Owns

- `moiric-ratchet-and-realm-custody` (`nomos-core::governor::silicon::MoiricRatchetAndRealmCustody`), anchored by `SM-GOVERNOR-008`.
- `services.nomos.realmsPublicReader` (`nix/modules/realms-public-reader.nix`).

## Oracle

- `moiric_ratchet_and_realm_custody_oracle` (`SM-GOVERNOR-008`, N12) in `crates/core/nomos-core/tests/halda_and_silicon_governor_oracle.rs`.
- Black-box facade and composable command-line interface integration suites in `crates/app/nomos-app/tests/capability_facade_oracle.rs` and `crates/bin/nomos-ctl/tests/composable_capability_cli_oracle.rs`.
- Deterministic zero-allocation fuzz harness and committed seed corpus for `moiric-ratchet-and-realm-custody` in `crates/bin/nomos-xtask/src/fuzz.rs` and `verification/fuzz/moiric-ratchet-and-realm-custody/`.
- NixOS module evaluation assertions verified via `nix eval` across valid and rejected `services.nomos.realmsPublicReader` configurations.

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `nomos_core::governor::silicon::MoiricRatchetAndRealmCustody::evaluate` | $O(1)$ | $O(1)$ | yes | proof and zero-alloc `#![no_std]` fuzz ceiling (`0` allocs) |
| `nomos_app::capabilities::evaluate_moiric_ratchet_custody` | $O(1)$ | $O(1)$ | no | direct delegation proof |

## ADRs and Trust-Boundary Commits

- [ADR 0044](../../adr/0044-moiric-ratchet-and-realm-custody.md) (`Trust-Boundary: specification`).
- Frozen black-box oracle, semantic-mutant `SM-GOVERNOR-008`, and `moiric-ratchet-and-realm-custody` fuzz corpus commit (`Trust-Boundary: verifier`).
- Inside-out implementation commits for `nomos-core`, `nomos-app`, `nomos-ctl`, and `nix` (`[implementation]`).
- Clean-tree verification receipt commit (`Trust-Boundary: verifier`).

## Deletes

None.

## Depends On

- [ADR 0039](../../adr/0039-halda-placement-silicon-governor-and-debloat.md), [ADR 0040](../../adr/0040-no-std-ports-and-composable-capability-cli.md), [ADR 0042](../../adr/0042-many-body-silicon-interference-and-three-pipe-admission.md), and [ADR 0043](../../adr/0043-authenticated-private-mesh-serving-and-idle-park.md).

## Unchecked

- Live systemd `DynamicUser`, `ReadOnlyPaths`, and `InaccessiblePaths` mount-namespace enforcement requires a booted NixOS host and is outside pure core admission and offline NixOS evaluation checks.
- Root-only Debian container semantic mutants run in CI rather than locally.
