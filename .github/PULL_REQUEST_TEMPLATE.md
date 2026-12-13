## What and Why

<!-- What this changes and why, in two to four sentences. Mechanism, not adjectives. -->

## Slice

<!--
The slice card under docs/plans/slices/ that this pull request delivers, or
"none: <reason>" for a change that is not a slice (a typo, a dependency pin).
ADR 0022 defines slices.
-->

Slice card:

## Layers

<!--
One row per hexagon layer. Write "untouched" for every layer this change does
not modify. A layer that changes and is not listed on the slice card is a
scope change: update the card first.
-->

| Layer | Change |
| --- | --- |
| Core (`crates/core/`) | untouched |
| Port (`crates/ports/`) | untouched |
| App (`crates/app/`) | untouched |
| Adapter (`crates/adapters/`) | untouched |
| Bin (`crates/bin/`) | untouched |

## Capabilities

<!--
Which owned capabilities this change reuses, which owner it extends, and any
new capability with the owner it is registered under. Copying an existing
capability into another crate is a defect, not a design. Until
docs/architecture/capabilities.toml lands (slice S01), name the owning module.
-->

- Reuses:
- Extends:
- New:

## Oracle

<!--
What judges this change, from outside the code: an invariant in docs/formal/,
an exhaustive truth table, an independent reference, a metamorphic relation,
a semantic mutant in tests/semantic-mutants/corpus.toml, or a proof
obligation. Name the test. If a test was written alongside the code it tests,
say it is a regression test.
-->

## Anti-Gaming and Frozen Proof

<!--
ADR 0033 and .agents/skills/frozen-proof/SKILL.md. State:
1. Whether verifier commits froze black-box tests, SM-* anchors, and fuzz cover
   milestones ahead of implementation commits (or write "exempt: <reason>" for
   docs-only / non-behavioral changes).
2. Active SM-* anchors added or exercised for touched capabilities.
3. Fuzz targets, cover milestones reached, and diff-mutant disposition
   (caught / unviable / excused in verification/equivalent-mutants.toml).
Never cite a coverage percentage or mutation-score percentage (ADR 0015 §8).
-->

## Complexity

<!--
docs/formal/complexity-evidence.md. One row per function added or changed in
core, app, and adapters, and per port method. Use named size variables
(|V|, |E|, |C|, |J|, b, ...), never a bare n. Hot paths need an argument and a
deterministic scaling record; a row without a receipt says "not run".
A change that touches no algorithm writes "exempt: <reason>" and deletes the table.
-->

| Function | Layer | Time | Aux space | Steady-state allocs | Previous | Formal bound | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
|  |  |  |  |  |  |  |  |

Argument:

<!-- For each row: loop structure, the invariant bounding each loop, amortization. Cite lines. -->

## Trust Boundary

<!-- Each commit that carries a Trust-Boundary line, its class, and what it changes or weakens. "none" if there are none. -->

## Deletions

<!-- Code this change retires, and the net line count. Reported, never a target. -->

## Commands Run

<!-- Each command with its result as printed. A command not run says "not run" and why. -->

- [ ] `cargo fmt --all --check`
- [ ] `cargo check --workspace --locked`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] `cargo test --workspace --locked`
- [ ] `cargo xtask check-layers`
- [ ] `cargo xtask check-core-purity`
- [ ] `cargo xtask capabilities check`
- [ ] `cargo xtask check-evidence-tests`
- [ ] `cargo xtask check-test-hygiene`
- [ ] `cargo xtask check-trust-boundary --base <base>`
- [ ] `cargo xtask fuzz`
- [ ] `cargo xtask receipts validate`
- [ ] `cargo xtask mutants semantic`
- [ ] `cargo xtask mutants diff --base <base>`

Receipts written:

## Unchecked Behavior

<!-- What this change does not establish. Something always belongs here. -->
