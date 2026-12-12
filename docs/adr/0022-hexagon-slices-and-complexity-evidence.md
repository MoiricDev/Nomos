# ADR 0022: Hexagon Slices, a Capability Registry, and Complexity Evidence

- **Status.** Accepted. The project owner made this decision on 2026-12-12.
- **Date.** 2026-12-12

## Context

Most code in Nomos is written by language models ([ADR 0015](0015-generator-verifier-development-model.md)). A generator that cannot see where a capability already lives writes it again. An audit on 2026-12-12 found the result in several places:

- `Cell` and `JournaledCell` carry near-identical handle and settle loops (`crates/app/nomos-app/src/driver.rs`).
- Loom re-implements a use case in `kernel_svc.rs` instead of calling `nomos-app`.
- The GCP adapter hides retry and poll loops behind single port methods.
- Two diverged copies of a cloud-offload tool exist outside the repository, one with the invariants and one with the effects.
- Two copies of the same packet engine exist, one in Nomos and one in a sibling project.

A second failure is quieter. [warp.md](../formal/warp.md) states a bound for topological ordering that the code does not meet, and no check compares them.

The gates of ADR 0015 judge whether a change is correct. Nothing judges whether it duplicates a capability that already has an owner, or what it costs.

## Decision

### 1. Work Is Delivered as Hexagon Slices

A slice is one capability carried through the layers it needs (core, port, app, adapter, bin) and no others. It is planned on a slice card under `docs/plans/slices/`, which states, for each layer, what changes or that nothing does, along with what the slice reuses, what judges it, and what it deletes. A slice is one stacked `jj` pull request, committed from the inside out: oracle and specification first, then core, port, app, adapter, bin, and last, the deletion of the code it supersedes.

### 2. Each Capability Has One Owner

`docs/architecture/capabilities.toml` will map each shared capability to one owning layer, module, and symbol, with its consumers and the patterns that would redefine it. A change that needs a capability extends its owner or adds itself as a consumer. It does not copy it. `cargo xtask capabilities check` will enforce the registry, with stable codes. Both the registry and the check are the work of slice S01; until they land, the slice card's **Reuses** row is checked in review.

### 3. Complexity Is Declared and Evidenced

Every change that adds or alters an algorithm declares its time and space cost in named size variables, with evidence, as [complexity-evidence.md](../formal/complexity-evidence.md) defines. Hot paths need a written argument and a deterministic scaling relation. Wall time is never evidence of a bound.

### 4. The Change Templates Are Verifier Paths

The pull-request template, the issue forms, `CODEOWNERS`, and the importable rulesets define what a change must state and who must approve it. A generator that could edit them could weaken the requirement it is judged against. They join the verifier paths in `verification/trust-boundary.toml`.

### 5. Enforcement Arrives in Order

| Step | Enforces | When |
| --- | --- | --- |
| Templates | Declarations exist and a reviewer reads them | This ADR |
| `cargo xtask check-change-template` | The pull request body has every required section, filled or explicitly exempt | Slice S01 |
| `cargo xtask capabilities check` | No capability is redefined outside its owner | Slice S01 |
| `cargo xtask complexity` | Hot-path scaling relations, recorded as receipts | Slice S01 |

Each tool lands as a `Trust-Boundary: verifier` commit with its negative controls, like every gate before it.

## Alternatives

- **Rely on review alone.** Rejected. Review is what let the duplications above in.
- **Coverage or benchmark thresholds.** Rejected. ADR 0015 already rules out scores as targets. A scaling relation is a falsifier: it tests a declared property, it does not grade one.
- **Wall-time benchmarks in CI.** Rejected as evidence of a bound, because runner noise exceeds the effect sizes that matter here. They can still be recorded.

## Consequences

- Every pull request is longer. A refactor that touches no algorithm marks its complexity section exempt in one line.
- Bounds in `docs/formal/` become checkable claims. The Warp gap is the first entry in the Known Gaps of `complexity-evidence.md`.
- Agents working in parallel have a registry to consult before adding a type, so two slices that need the same clock or lease converge on one owner.
