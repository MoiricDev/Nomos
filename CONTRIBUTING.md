# Contributing to Nomos

Thanks for being here. Nomos is alpha software, so the most valuable contributions are careful ones: sharper semantics, cleaner boundaries, and tests that pin invariants down.

## Before You Start

Read these, in order:

1. [README](README.md): what Nomos is for.
2. [Project specification](docs/PROJECT-SPEC.md): the model, the vocabulary, and safety invariants N1–N13.
3. [Architecture](docs/architecture/): how the code is organized.
4. [Architecture decision record (ADR) 0000](docs/adr/0000-foundations.md): the hexagonal layout, the dependency rule, and the pinned toolchain.
5. [Research](docs/research/): what has been questioned, what was corrected, and which experiments come next.
6. [ADR 0022](docs/adr/0022-hexagon-slices-and-complexity-evidence.md), [ADR 0033](docs/adr/0033-anti-gaming-verification-and-frozen-proof.md), and [complexity-evidence.md](docs/formal/complexity-evidence.md): how work is scoped into two-room frozen-proof slices, how anti-gaming gates judge it, and what a change states about its cost.

For anything bigger than a small fix, open a **Slice** issue first. The form asks which layers the work touches, what it reuses, what will judge it, and what it should cost. Agreeing on those is cheaper than rewriting the code.

## Toolchain

Rust is pinned in `rust-toolchain.toml`. With rustup installed, the right toolchain is selected automatically.

Run these before opening a pull request. CI runs the same checks.

```sh
cargo fmt    --all --check
cargo check  --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test   --workspace --locked
cargo xtask  check-layers
cargo xtask  check-core-purity
cargo xtask  capabilities check
cargo xtask  check-evidence-tests
cargo xtask  check-test-hygiene
cargo xtask  fuzz
cargo xtask  research verify-all docs/research
cargo xtask  check-trust-boundary --base origin/<target branch>
cargo xtask  check-change-template --file <pr-body.md>
cargo xtask  receipts validate
cargo xtask  mutants semantic
cargo xtask  mutants diff --base origin/<target branch>
```

`nix develop` (from `flake.nix`) enters a reproducible shell carrying `rust-analyzer`, `nixd` (configured by `.nixd.json` against pinned `nixos-26.11` options), `jujutsu`, `cargo-mutants`, and `vale`. Automated agents and contributors can also query exact locked crate signatures and pinned `nixos-26.11` options via `cargo xtask lookup` or the stdio MCP server in `.mcp.json` (`cargo xtask mcp`).

`check-layers` is the dependency rule as a check, over the declared and resolved graphs ([ADR 0000](docs/adr/0000-foundations.md)); dev and build dependencies get no exemption, and nothing depends on a `bin/` crate. `check-core-purity` holds the core crates to `crates/core/PURITY.toml` ([ADR 0016](docs/adr/0016-core-purity.md)). `check-trust-boundary` checks that every commit on your branch declares its specification and verifier changes (below). `check-evidence-tests` checks that the tests the semantic-mutant corpus names cannot be edited as if they were implementation, and `check-workflow-pins` that every workflow action is pinned to a full commit SHA. `receipts validate` and `mutants semantic` check the records and the semantic-mutant corpus. Each gate is tested against fixtures under `tests/fixtures/`, one case per failure code, and each failure prints its code.

## Where Code Goes

The workspace is arranged as ports and adapters:

```mermaid
flowchart LR
    bin["crates/bin/<br/>CLIs, composition roots"] --> app["crates/app/<br/>use cases"]
    bin --> adapters["crates/adapters/<br/>nomos-&lt;port&gt;-&lt;technology&gt;"]
    app --> core["crates/core/<br/>domain"]
    app --> ports["crates/ports/<br/>contracts"]
    adapters -.-> ports
    ports --> core
```

- **Dependencies point inward.** `core/` depends on nothing. `app/` never depends on `adapters/`. Only `bin/` wires adapters to ports.
- **One port per adapter.** A new technology, such as a storage engine, a secrets backend, or a transport, is a new adapter crate named `nomos-<port>-<technology>`. It never adds a dependency to the core.
- **ADRs for structure.** Any new crate, new port, or change to the dependency rule needs an ADR.
- **Ports carry domain types.** A port signature names `nomos-core` types, never a serde derive, an HTTP type, or a socket. Wire formats belong to the adapter that speaks them.
- **A port method is one I/O operation.** Retries, backoff, and polling are pure policy in core, driven by the use case in `app/`. An adapter that loops inside a port method hides its cost and cannot be tested deterministically.

## Slices and Complexity

Work arrives as slices ([ADR 0022](docs/adr/0022-hexagon-slices-and-complexity-evidence.md)). A slice carries one capability through the layers it needs and leaves the others alone. Its card under [docs/plans/slices/](docs/plans/slices/) says what changes in core, port, app, adapter, and bin, or that nothing does; what it reuses; what judges it; and what it deletes. Its commits land from the inside out, one layer per commit.

Two rules follow from it:

- **One owner per capability.** Before adding a clock, a lease, a retry loop, a driver loop, a request ID, or a budget calculation, find the module that already owns it in `docs/architecture/capabilities.toml` and extend that module. Every active capability also names at least one active `SM-*` semantic mutant in `tests/semantic-mutants/corpus.toml`. A second copy is a defect even when it passes its tests.
- **Declare what it costs.** Each function you add or change in core, app, or an adapter, and each port method, gets a time and auxiliary-space bound in named size variables, such as $O(\lvert V \rvert + \lvert E \rvert)$ rather than $O(n)$, with an argument. Hot paths also need a deterministic scaling record: allocation or instruction counts at doubling sizes, not wall time. [complexity-evidence.md](docs/formal/complexity-evidence.md) has the cost model and lists the hot paths. A change that touches no algorithm says so in one line.

The pull-request template asks for each of these. Fill every section; *untouched*, *exempt*, and *not run* are answers, a blank is not.

## Design Rules

- **Vocabulary.** Use the terms from spec §3 exactly: Canon, Condition, Observation, Assessment, Variance, Indeterminate, Obligation, Settled, Action, Plan, Trait, Cipher, Trace, Enforce, Event, Event Log. One concept, one name. A failed observation is Indeterminate, never a Variance.
- **Invariants first.** A change must not weaken N1–N13. If it touches one, say which, and add or extend a test for it.
- **Typed operations, not shell.** Substrate uses native interfaces such as D-Bus and syscalls. Arbitrary command execution is not a reconciliation primitive.
- **No secret plaintext.** Cipher values never appear in Events, Plans, Trace output, errors, or logs.
- **Deterministic by default.** Nothing that feeds compilation or planning depends on iteration order, hash seeds, or wall-clock time.
- **Tooling is Rust.** Checks, generators, and reproducers live in `crates/bin/nomos-xtask` and run as `cargo xtask <command>` ([ADR 0003](docs/adr/0003-xtask-tooling-crate.md)), not in scripts.
- **Specifications are protected.** A check that passes because its specification was weakened proves nothing. Loosened postconditions, added assumptions, ignored tests, and code moved out of a verifier's view are trust-boundary changes: keep them in their own commit, declare them, and say what they weaken.
- **Core crates are pure.** `crates/core/` is `no_std`, panic-free outside tests, and takes external dependencies only through `crates/core/PURITY.toml`. Effects are data the application layer performs ([core-purity.md](docs/formal/core-purity.md)).

## How Code Is Judged

Most code here is written by language models and reviewed by people, and the rules assume it ([ADR 0015](docs/adr/0015-generator-verifier-development-model.md)). The short version, for a human contributor:

- **Oracle changes are declared.** `docs/PROJECT-SPEC.md`, `docs/formal/`, `formal/`, `docs/adr/`, and `docs/architecture/capabilities.toml` are the specification; `crates/bin/nomos-xtask/`, `tests/`, `crates/*/*/tests/` (the integration tests of every crate), `verification/`, `crates/core/PURITY.toml`, `.github/workflows/`, the change templates, `.github/CODEOWNERS`, `.github/rulesets/`, `.agents/`, `.claude/`, `.mcp.json`, `.cargo/`, the root `Cargo.toml`, and `rust-toolchain.toml` are the verifier. A commit that changes one carries `Trust-Boundary: specification` or `Trust-Boundary: verifier` in its body and changes no implementation crate. One that adds an ignored test, a skipped mutant, an allowed panic lint, or an assumption carries `Trust-Boundary: escape-hatch`. CI fails otherwise, and validates pull-request bodies with `cargo xtask check-change-template`. The line asks for review; it is not a pass.
- **Two-room frozen-proof slices.** Behavior changes follow `.agents/skills/frozen-proof/SKILL.md` ([ADR 0033](docs/adr/0033-anti-gaming-verification-and-frozen-proof.md)): freeze black-box tests, `SM-*` anchors, and `fuzz` `cover` milestones in a `Trust-Boundary: verifier` commit from the specification before committing implementation changes, then run `cargo xtask verify-slice --base origin/develop`.
- **Anti-gaming hygiene, fuzzing, and diff mutants.** `check-test-hygiene` rejects unclassified workspace paths, discarded kernel decisions (`let _ = step_*(...)`), and `.is_ok()`-only assertions. `cargo xtask fuzz` enforces non-zero `cover` milestone hits and linear `stats_alloc` allocation ceilings across codecs and state machines. `cargo xtask mutants diff` mutates changed implementation lines on pull requests and requires every viable mutant to be caught or classified in `verification/equivalent-mutants.toml`. No coverage or mutation percentage is ever a target.
- **A test is evidence for a property when its oracle comes from outside the code:** an invariant in `docs/formal/`, an exhaustive truth table, an independently written reference, a metamorphic relation, or a proof obligation. A test written alongside the code it tests is a regression test, which is useful and different.
- **Records, not claims.** A check counts when a receipt under `verification/receipts/` says it ran, written by `cargo xtask receipts record`. The [verification matrix](docs/formal/verification-matrix.md) is filled from receipts and result records only; a row without one says *not run*.
- **Mutation testing has no score.** `cargo mutants` runs on a schedule; every survivor is classified by a person. The [semantic-mutant corpus](tests/semantic-mutants/README.md) names the wrong behaviors each kernel must reject before it lands.
- **Rebase merges only, never squash.** The ruleset keeps history linear and lands each commit with its own message, so every `Trust-Boundary:` declaration survives across single and stacked `jj` pull requests. A squash would fold an oracle commit and an implementation commit into one.

## Documentation

### Voice and Mechanics

Prose follows the [Kennedy prose specification](docs/style/prose-spec.yaml). Direct, compact, skeptical, and built on mechanisms rather than labels. Humor is welcome when it is dry and rare. [docs/style/README.md](docs/style/README.md) has the short form, the formatting mechanics, and which rules are automated.

CI runs the prose linter as an advisory check that never blocks a merge. Running it locally first saves a round trip:

```sh
.vale/lint.sh
```

### Diagrams

- **Mermaid only.** GitHub renders Mermaid. ASCII art and box-drawing characters fall apart across fonts and viewers. Fenced code blocks are for code, commands, pseudocode, and sample output.
- **No labels on arrows or state transitions.** GitHub's renderer can fail on labeled arrows (`A -- text --> B`, `A -->|text| B`, `S1 --> S2: text`) with "Could not find a suitable point for the given distance". Put the text in a node, route the arrow through a small label node (`A --> L(["text"]) --> B`), or explain transitions in a table under the diagram.

### Where Documents Go

- Algorithms and proofs go in `docs/formal/`. Machine-checked TLA+ models go in `formal/tla/`.
- Decisions go in `docs/adr/`, numbered sequentially, with the Status, Date, Context, Decision, and Consequences layout.

## Commits, Branches, and Pull Requests

- Keep each pull request to one change. Refactors and behavior changes go separately, and oracle changes go in their own commits with their `Trust-Boundary:` line.
- Write commit subjects in the imperative ("Add Warp cycle detection") and explain *why* in the body.
- Slice work lives on a stacked Jujutsu (`jj`) bookmark named `stack/<release>/<nn>-<name>`; older milestone work used `milestone/<nn>-<name>` from the [grounding plan](docs/research/2026-09-28-typed-core/grounding-plan.md). A slice or milestone is referred to by that name, never by a pull-request number.
- `develop` is the integration trunk; `main` is the release pointer, moved by the owner to a tagged commit whose checks passed. Until `develop` exists, stacks target `main`.
- Write collaborator `@kennmosoti-maker` opens the pull requests, and `.github/CODEOWNERS` routes every path's review through `@kmosoti`.
- Update docs and ADRs in the same pull request as the change they describe.
- CI is green before review.

## Security Issues

Do not open a public issue. Follow [SECURITY.md](SECURITY.md).

## License

Nomos is licensed under the [Apache License 2.0](LICENSE). By submitting a contribution, you agree that it is licensed under the same terms, as described in section 5 of the license.
