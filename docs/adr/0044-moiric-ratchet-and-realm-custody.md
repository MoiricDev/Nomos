# ADR 0044: Moiric Promotion Ratchet and Public Realms Custody

- **Status:** Accepted
- **Date:** 2026-12-17

## Context

Promoting candidate inference artifacts onto an edge Graphics Processing Unit (GPU) node and serving curated research records over the public internet introduce two coupled custody hazards that earlier silicon governors do not enforce ([ADR 0042](0042-many-body-silicon-interference-and-three-pipe-admission.md), [ADR 0043](0043-authenticated-private-mesh-serving-and-idle-park.md)). First, promoting a candidate model or kernel without verified unpinned dual-rail power telemetry, bounded evaluation Negative Log-Likelihood (NLL) drift, free Video Random Access Memory (VRAM) reserve, zero idle-parked VRAM retention, and non-regression across latency and energy causes silent quality or efficiency regressions on edge hardware.

Second, exposing a public Realms reader over the internet creates a data-exfiltration path if the serving process holds any open file descriptor into the private vault, opens the public Structured Query Language (SQL) database writable, enables mutation routes, or leaks public-to-private citations. Enforcing both promotion custody and read-only Realms isolation requires a pure admission guard in `nomos-core` paired with a hardened declarative NixOS service module.

## Decision

1. **Pure `#![no_std]` Moiric Ratchet and Realms Custody (`nomos-core::governor::silicon::MoiricRatchetAndRealmCustody`).** Add `RealmExposureScope`, `MoiricRatchetCustodyObservation`, `MoiricRatchetRejectReason`, `MoiricRatchetCustodyReport`, and `MoiricRatchetAndRealmCustody::evaluate` in `nomos-core::governor::silicon` executing in $O(1)$ time and $O(1)$ auxiliary stack space with zero heap allocations and zero floating-point arithmetic. Admission enforces the following rules:
   - **Realms public-internet custody.** When `realm_exposure` is `RealmExposureScope::PublicInternet`, any open private vault file descriptor (`private_vault_fds_open > 0`), writable public database (`public_db_readonly == false`), enabled mutation route (`mutation_routes_enabled == true`), or public-to-private citation leak (`public_to_private_citations > 0`) returns `Assessment::Variance(Variance::Broken)` (`admitted = false`). When `realm_exposure` is `RealmExposureScope::PrivateMesh`, public-internet reader fields are not required.
   - **Edge promotion ratchet guardrails.** Candidate promotion requires `unpinned_power_verified == true`, strictly positive incumbent and candidate latency and energy (`ns_per_tok > 0`, `dual_rail_uj_per_task > 0`), `eval_nll_delta_micro_nats <= 500`, `vram_free_serving_mib >= 500`, `vram_idle_parked_mib == 0`, and non-regression within the `50` basis-point deadband (`candidate * 10_000 <= incumbent * 10_050`) on both `ns_per_tok` and `dual_rail_uj_per_task`. The report also surfaces `ratchet_monotonic_improvement` when at least one axis improves by at least `50` basis points (`candidate * 10_000 <= incumbent * 9_950`). Any guardrail failure returns `Assessment::Variance(Variance::Broken)`.
   - **Invariant N13 preservation.** Missing required telemetry (`None`) returns `Assessment::Indeterminate(Reason::CollectionFailed(CollectionFailure::Unavailable))` (`admitted = false`), never `Variance`.
2. **One-to-One Capability Registration, Application Facade, and Composable CLI.** Register `moiric-ratchet-and-realm-custody` (`SM-GOVERNOR-008`) as the nineteenth active capability in `docs/architecture/capabilities.toml` with single-owner symbol `nomos-core::governor::silicon::MoiricRatchetAndRealmCustody`, `api_surface`, `cli_command`, and `forbid_redefinition` rules. Export `evaluate_moiric_ratchet_custody` in `nomos-app::capabilities`. Expose `nomos-ctl silicon admit-ratchet-promotion` with strict JavaScript Object Notation (JSON) object, key, type, duplicate-key, and negative-zero validation, pre-open non-regular file rejection for input paths, bounded `16` mebibyte input reads, and deterministic exit codes (`0` admitted, `1` input/output error, `2` usage or JSON parse error, `3` domain rejection with `0` bytes on `stderr`), updating `nomos-ctl capabilities` to nineteen entries in parity with `docs/architecture/capabilities.toml`.
3. **Declarative NixOS Public Realms Reader Module (`nix/modules/realms-public-reader.nix`).** Export `nixosModules.realms-public-reader` in `flake.nix` defining `services.nomos.realmsPublicReader`. Evaluation assertions reject `/nix/store`, `/tmp`, `/var/tmp`, `/dev/shm`, traversal segments (`..` and `.`), double slashes, trailing slashes, overlapping vault and public database paths, control characters, and mutation or override flags in `extraArgs`. The systemd service enables `DynamicUser=true`, `ReadOnlyPaths=[ cfg.publicDatabaseFile ]`, and `InaccessiblePaths=[ cfg.privateVaultDir "/tmp" "/dev/shm" ]`.

```mermaid
flowchart LR
    Obs["Promotion Metrics and Realms Custody Observation"] --> Eval["MoiricRatchetAndRealmCustody::evaluate"]
    Eval --> VaultLbl(["Public Vault FD, Writable DB, Mutation Route, or Private Citation"]) --> Broken["Variance::Broken (Exit 3)"]
    Eval --> MissLbl(["Missing Required Telemetry"]) --> Indet["Assessment::Indeterminate (Exit 3)"]
    Eval --> RatchetLbl(["Unverified Power, NLL > 500, VRAM < 500, Idle VRAM != 0, or > 50 bps Regression"]) --> Broken
    Eval --> OkLbl(["All Promotion and Custody Guardrails Satisfied"]) --> Sat["Assessment::Satisfied (Exit 0)"]
```

## Consequences

- `nomos-core::governor::silicon::MoiricRatchetAndRealmCustody` is the single owner of `moiric-ratchet-and-realm-custody`, reusing `Assessment`, `Reason`, `Variance`, and `CollectionFailure`, and anchored by `SM-GOVERNOR-008`.
- All six port crates under `crates/ports/*` and all adapters under `crates/adapters/*` remain untouched.
- `nomos-ctl capabilities --format json` reports all nineteen active capabilities in parity with `docs/architecture/capabilities.toml`.
- Public Realms reader hosts inherit evaluation-time path and flag assertions plus read-only systemd filesystem sandboxing via `services.nomos.realmsPublicReader`.
