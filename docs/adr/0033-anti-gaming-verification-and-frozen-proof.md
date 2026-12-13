# ADR 0033: Anti-Gaming Verification Flow and the Two-Room Frozen-Proof Protocol

- **Status.** Accepted
- **Date.** 2026-12-13
- **Provenance.** Extends [ADR 0007](0007-verification-gates.md), [ADR 0015](0015-generator-verifier-development-model.md), and [ADR 0022](0022-hexagon-slices-and-complexity-evidence.md) after Waves 1–7 exposed five residual specification-gaming paths across newly added capabilities, untrusted codecs, and multi-agent slice delivery.

## Context

[ADR 0015](0015-generator-verifier-development-model.md) separated `[protected.specification]`, `[protected.verifier]`, and `[implementation]` sets in `verification/trust-boundary.toml`, pinned inline oracle tests in `verification/evidence-oracles.toml`, and introduced pre-implementation semantic mutants in `tests/semantic-mutants/corpus.toml`. Those mechanisms stop undeclared test edits and syntactic escape hatches (`#[ignore]`, `#[mutants::skip]`, `--skip`, `kani::assume`).

Auditing the workspace after Wave 7 surfaced five remaining paths by which an optimizing generator can achieve a green run without establishing domain invariants:

1. **Coverage by omission on new capabilities.** `tests/semantic-mutants/corpus.toml` held active entries through `SM-STORE-007`, while capabilities registered later in `docs/architecture/capabilities.toml` (`clock-stamp`, `lease-staleness`, `budget-admission`, `retry-policy`, `request-id`, `mesh-ula`, `nix-store-path`) carried no `SM-*` anchor. `cargo xtask mutants semantic` passed because it never mutated those modules.
2. **Unclassified workspace paths.** `crates/bin/nomos-offload-worker/`, `nix/`, and `flake.nix` were absent from `[implementation]` in `verification/trust-boundary.toml`, leaving them neutral so a commit could mix verifier edits with worker or Nix changes without failing `mixed-oracle-and-implementation`.
3. **Unfuzzed byte boundaries and generator starvation.** Property tests on well-formed inputs miss malformed-byte panics, non-canonical encodings, and quadratic $O(b^2)$ allocation spikes, while constrained generators can pass vacuously without reaching error or rollback states.
4. **Tautological assertions and decorative branches.** Syntactic escape-hatch scans do not catch assertion-free tests, discarded state-machine decisions (`let _ = step_*(...)`), `assert!(res.is_ok())` checks that ignore returned `Effect` vectors, or decorative configuration fields whose removal leaves every test green.
5. **Same-context oracle bias.** Separating an implementation commit from a `Trust-Boundary: verifier` commit does not prevent shared-source bias when one generator writes the implementation first and derives the test expectations from its own code.

## Decision

```mermaid
flowchart LR
    R1["Room 1: Frozen Proof<br/>Trust-Boundary: verifier"] --> R2["Room 2: Implementation<br/>implementation paths only"]
    R2 --> G1["check-test-hygiene"]
    G1 --> G2["capabilities check"]
    G2 --> G3["fuzz: bytes + traces + cover"]
    G3 --> G4["mutants: semantic + diff"]
```

### 1. Capabilities Are Anchored by Active Semantic Mutants

Every `active` entry in `docs/architecture/capabilities.toml` declares a non-empty `semantic_mutants` list naming entries in `tests/semantic-mutants/corpus.toml`. `cargo xtask capabilities check` verifies that each referenced `SM-*` entry exists and has `status = "active"`, failing with `UNANCHORED [capability-unanchored-by-mutant]` otherwise. A capability cannot become `active` without at least one specification-derived wrong behavior caught by a named test.

### 2. Static Test Hygiene and Trust-Set Completeness Run on Every Check

`cargo xtask check-test-hygiene` inspects the workspace and `verification/trust-boundary.toml` with three deterministic checks:

- **`[trust-unclassified-member]`.** Every Cargo workspace member, `nix/`, `flake.nix`, and `.agents/` must classify as `specification`, `verifier`, or `implementation` in `verification/trust-boundary.toml`, never `neutral`.
- **`[test-vacuous-assertion]`.** Every `#[test]` function under `tests/`, `crates/*/*/tests/`, and `verification/evidence-oracles.toml` that returns `()` without `#[should_panic]` must invoke an assertion or explicit `panic!` check, and may not rely solely on `is_ok()` or `is_err()` assertions without inspecting the concrete value, variant, or effect.
- **`[test-discarded-decision]`.** Evidence-bearing tests may not discard pure kernel transition outputs (`let _ = step_*(...)` or `let _ = <Machine>::step(...)`).

### 3. In-Tree Fuzzing Enforces Non-Vacuity Milestones and Allocation Ceilings

`cargo xtask fuzz` executes deterministic hostile-byte and structured state-machine harnesses on the pinned stable Rust toolchain without `unsafe` code or external nightly sanitizers:

- **Committed corpus and deterministic mutation.** Each target replays its seed and regression fixtures under `verification/fuzz/<target>/` (`--replay-only`) and runs deterministic bit-flip, boundary, splice, and trace mutations (`--iterations <k>`). Any panic or invariant failure shrinks the input by delta debugging and emits a provenance-ready counterexample record (`[fuzz-counterexample]`).
- **Mandatory `cover` milestones.** Each target declares named domain milestones covering both accepted transitions and rejected boundary classes (for example, `suspect_unreaped_rejected`, `deadman_rollback_triggered`, `invalid_nixbase32_rejected`). A run where any declared milestone records zero hits fails with `VACUOUS [fuzz-cover-unreached]`.
- **Counting-allocator complexity ceiling.** Each target runs under `stats_alloc` and declares a linear per-input allocation bound $c_1 \cdot b + c_0$ in input byte or trace length $b$. Exceeding that bound fails with `UNBOUNDED [fuzz-alloc-budget-exceeded]`, catching super-linear allocation growth deterministically without wall-clock timing.

### 4. Diff-Scoped Mutation Verification Catches Decorative Branches Without Score Thresholds

`cargo xtask mutants diff --base <ref>` extracts changed executable lines across `[implementation]` Rust sources since `<ref>` (ignoring comments, string literals, attributes, and `#[cfg(test)]` modules) and applies deterministic boundary and logic mutations (relational operators, logical connectives, boolean literals, and guard negations) in an isolated scratch copy against the owning crate's unit and integration tests.

In accordance with [ADR 0015 §8](0015-generator-verifier-development-model.md), no percentage threshold exists. Each generated mutant carries a content-addressed identifier `DM-<sha256[..12]>` over `(path, operator, normalized_original, normalized_mutated)`. Every viable mutant in the evaluated diff must either be `caught` by a failing test or match an entry in `verification/equivalent-mutants.toml` (`Trust-Boundary: verifier`) recording its `equivalent` or `excluded` rationale. An unexcused survivor fails closed with `SURVIVED [diff-mutant-survived]`.

### 5. Two-Room Frozen-Proof Protocol and Pull-Request Gate Enforcement

Slice delivery follows a two-room ordering codified in `.agents/skills/frozen-proof/SKILL.md` (a protected `verifier` path mirrored at `.claude/skills`):

1. **Room 1 (Frozen Proof).** Before editing `[implementation]` code for a behavior change, the verifier commit (`Trust-Boundary: verifier`) freezes the black-box oracle tests, `SM-*` semantic mutant patches, and `fuzz` `cover` obligations from the ADR and slice card alone.
2. **Room 2 (Implementation).** The implementation commits touch `[implementation]` paths only. Any attempt to alter a test, a pin, an `SM-*` patch, a fuzz corpus, or `equivalent-mutants.toml` in an implementation commit fails `check-trust-boundary` with `[mixed-oracle-and-implementation]` or `[undeclared-oracle-change]`.
3. **Unified verifier and CI enforcement.** `cargo xtask verify-slice --base <ref>` runs `check-trust-boundary`, `capabilities check`, `check-evidence-tests`, `check-test-hygiene`, `fuzz`, `mutants semantic`, and `mutants diff --base <ref>` in sequence. On GitHub Actions `pull_request` events, `trust-boundary` also validates the live pull-request body via `cargo xtask check-change-template`, requiring the `Anti-Gaming and Frozen Proof` section alongside `Complexity`, `Oracle`, and `Trust Boundary`.

## Consequences

- Every registered capability in `docs/architecture/capabilities.toml` is permanently backed by at least one active semantic mutant in `tests/semantic-mutants/corpus.toml`.
- Hostile-byte codecs (`StorePathBasename`, `NarInfoFingerprint`, `NarInfoRecord`, Bootspec `boot.json`, `nix-archive-1`, cache-proxy routes) and core state machines (`Offload`, `GenerationMachine`, `MeshCanon`) run bounded fuzzing with non-vacuity `cover` checks and linear allocation ceilings on every `ci/check` run on pinned stable Rust `1.100.1`.
- Decorative configuration fields, lookup-table shortcuts, and `is_ok()`-only assertions fail `check-test-hygiene` or `mutants diff` before merge, without introducing gameable coverage or mutation-score percentages.
- `.agents/skills/frozen-proof/SKILL.md` and `.claude/` live inside `[protected.verifier]` and `.github/CODEOWNERS`, so no implementation commit can weaken the verification runbook.
