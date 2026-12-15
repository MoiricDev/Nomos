# Slice 29: Sovereign Service and Observability Seam

## Scope

Add `nomos-core::dataplane::seam` (re-exported from `nomos-core::dataplane`) as specified in [ADR 0038](../../adr/0038-sovereign-service-and-observability-seam.md). The slice provides pure `#![no_std]` endpoint assessment (`assess_sovereign_service_seam`) and canonical dependency-ordered wiring planning (`plan_sovereign_seam_wiring`) for the `Spindle` (`fabrico11y.slice`), `Acumen`, and `HexCore` sovereign service seam, alongside NixOS service module wiring. Nomos owns infrastructure placement, socket hygiene, and observability seam readiness only; no cognitive Large Language Model (LLM) warrant logic lives in Nomos.

## Layers

| Layer | Status | Paths |
| --- | --- | --- |
| `crates/core/` | **Touched** | `crates/core/nomos-core/src/dataplane/seam.rs`, `crates/core/nomos-core/src/dataplane/mod.rs` |
| `crates/ports/` | Untouched | — |
| `crates/app/` | Untouched | — |
| `crates/adapters/` | Untouched | — |
| `crates/bin/` | Untouched | — |
| `nix/` | **Touched** | `nix/modules/nomos-sovereign-seam.nix`, `nix/modules/default.nix`, `nix/archetypes/edge-gpu-cell.nix`, `flake.nix` |
| `docs/` & `tests/` | **Touched** | `docs/adr/0038-*`, `docs/plans/slices/29-*`, `docs/architecture/capabilities.toml`, `docs/formal/oracle-map.md`, `crates/core/nomos-core/tests/sovereign_seam_oracle.rs`, `tests/semantic-mutants/`, `verification/receipts/` |

## Capabilities

- **Owned:** `sovereign-service-seam` (`nomos-core::dataplane::seam`), anchored by `SM-DATAPLANE-010` and `SM-DATAPLANE-011`.

## Complexity Evidence

| Function | Time Bound | Auxiliary Space | Named Variables |
| --- | --- | --- | --- |
| `assess_sovereign_service_seam` | $O(E)$ | $O(1)$ | $E$ = endpoint observation count ($E \le \text{MAX\_SEAM\_ENDPOINTS} = 8$) |
| `plan_sovereign_seam_wiring` | $O(E)$ | $O(1)$ | $E$ = endpoint observation count ($E \le \text{MAX\_SEAM\_ENDPOINTS} = 8$) |

## Verification Oracles

- `SM-DATAPLANE-010`: preserving `Indeterminate` on `ProbeFailed` and missing required roles (`Spindle`, `Acumen`) and enforcing canonical `Spindle -> Acumen -> HexCore` wiring order in `plan_sovereign_seam_wiring`.
- `SM-DATAPLANE-011`: rejecting ephemeral/invalid socket paths (`/tmp`, `/dev/shm`, relative, empty), non-loopback `dev_ingress_addr` values, duplicate roles, and `endpoints.len() > MAX_SEAM_ENDPOINTS`.
- Black-box integration oracle tests in `crates/core/nomos-core/tests/sovereign_seam_oracle.rs`.
