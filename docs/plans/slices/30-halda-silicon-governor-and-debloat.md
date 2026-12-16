# Slice 30: Halda-DP Placement, Silicon Governor, and Tooling Debloat

## Scope

Deliver the pure `#![no_std]` `Halda-DP` heterogeneous edge placement planner (`nomos-core::dataplane::halda`), the phase-aware `SiliconGovernor` finite state machine with `+45 MHz` clock-floor ratchet and `Assessment::Variance` hardware-health escalation (`nomos-core::governor::silicon`), the pure-Rust bounded JSON Schema validator retiring `jsonschema` from `nomos-xtask`, feature isolation of `nomos-ctl` offline SQLite commands from optional `cloud-gcs` transport, and NixOS 26.11 silicon governor and mesh inference-slice options ([ADR 0039](../../adr/0039-halda-placement-silicon-governor-and-debloat.md)).

## Layers

| Layer | Status | Paths |
| --- | --- | --- |
| `crates/core/` | **Touched** | `crates/core/nomos-core/src/dataplane/halda.rs`, `crates/core/nomos-core/src/dataplane/mod.rs`, `crates/core/nomos-core/src/governor/silicon.rs`, `crates/core/nomos-core/src/governor/mod.rs` |
| `crates/ports/` | Untouched | — |
| `crates/app/` | Untouched | — |
| `crates/adapters/` | Untouched | — |
| `crates/bin/` | **Touched** | `crates/bin/nomos-xtask/` (verifier debloat and fuzz harnesses), `crates/bin/nomos-ctl/{Cargo.toml,src/main.rs}` (optional `cloud-gcs` feature split) |
| `nix/` | **Touched** | `nix/modules/silicon-governor.nix`, `nix/modules/mesh.nix`, `nix/modules/default.nix`, `nix/archetypes/edge-gpu-cell.nix`, `flake.nix` |
| `docs/` & `tests/` | **Touched** | `docs/adr/0039-*`, `docs/plans/slices/30-*`, `docs/architecture/capabilities.toml`, `docs/formal/oracle-map.md`, `crates/core/nomos-core/tests/halda_and_silicon_governor_oracle.rs`, `crates/bin/nomos-ctl/tests/cli_smoke.rs`, `tests/semantic-mutants/`, `verification/fuzz/`, `verification/receipts/` |

## Capabilities

- **Reused:** `SmuClockFrame` (`nomos-core::dataplane::smu`) and `Assessment` / `Variance` / `Reason` (`nomos-core::assessment`).
- **Owned:** `halda-edge-placement` (`nomos-core::dataplane::halda`), anchored by `SM-DATAPLANE-012` and `SM-DATAPLANE-013`.
- **Owned:** `silicon-governor` (`nomos-core::governor::silicon`), anchored by `SM-GOVERNOR-001` and `SM-GOVERNOR-002`.

## Complexity Evidence

| Function | Time Bound | Auxiliary Space | Named Variables |
| --- | --- | --- | --- |
| `plan_halda_placement` | $O(L \cdot M)$ | $O(M)$ | $L$ = model layer count ($L \le 128$), $M$ = edge node count ($M \le 16$) |
| `step_silicon_governor` | $O(1)$ | $O(1)$ | Fixed-size state and sample structs |
| `schema::CompiledSchema::validate` | $O(B)$ | $O(D)$ | $B$ = JSON input byte length, $D \le 32$ = bounded nesting depth |

## Verification Oracles

- `SM-DATAPLANE-012`: excluding any edge node whose `psi_some_bps >= psi_yield_threshold_bps` from `plan_halda_placement`.
- `SM-DATAPLANE-013`: rejecting per-node RAM overcommitment and remote nodes whose `rtt_us > max_stage_rtt_us`.
- `SM-GOVERNOR-001`: preserving `Assessment::Indeterminate` on missing SMU/GPU telemetry or mismatched `ryzen_smu_drv` `0x00400005` ABI version (N13).
- `SM-GOVERNOR-002`: enforcing the monotonic `+45 MHz` clock-floor ratchet and `Assessment::Variance(Variance::Broken)` escalation on hardware-health faults.
- Black-box integration tests in `crates/core/nomos-core/tests/halda_and_silicon_governor_oracle.rs` and `crates/bin/nomos-ctl/tests/cli_smoke.rs`.
- Fuzz targets `halda_placement` and `silicon_governor` in `crates/bin/nomos-xtask/src/fuzz.rs` with `cover` milestones and `stats_alloc` linear ceilings.
