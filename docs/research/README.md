# Research

Dated research snapshots, the evaluation of each against the repository, and the experiments they propose. A snapshot is evidence about the design at one moment. The specification, ADRs, and formal documents remain the source of truth; a snapshot argues with them, and an ADR settles the argument.

| Snapshot | Scope | Status |
| --- | --- | --- |
| [2026-09-28-typed-core](2026-09-28-typed-core/README.md) | Typed core: algebraic Canon model, evidence and assessment, Warp gates, effect recovery, fencing, Event Log boundaries, verification discipline | Imported and evaluated. Decisions D1 and D2 recorded as ADRs 0004 to 0006. [Grounding plan](2026-09-28-typed-core/grounding-plan.md): `01-foundation-gates` to `04-warp-kernel` landed; six result records under `results/` |
| [2026-09-28-generator-verifier](2026-09-28-generator-verifier/README.md) | Digest: generator-verifier asymmetry, specification gaming, generated-test oracles, mutation, metamorphic and differential testing, receipts | Written from primary sources during `02-verification-foundation`; exploratory, fed [ADR 0015](../adr/0015-generator-verifier-development-model.md) |
| [2026-12-13-zero-copy-inference-dataplane](2026-12-13-zero-copy-inference-dataplane/README.md) | Zero-copy inference dataplane: storage boundary invariants, fabric clock floor, dual-registered memory arenas, cold 4096-byte model streaming, and decode-step launch roofline | Grounding plan and four hardware result records (`E0` to `E3`) landed under `results/` with [ADR 0034](../adr/0034-inference-dataplane-and-storage-boundaries.md) and [Slice 25](../plans/slices/25-inference-dataplane-and-research.md) |
| [2026-12-14-moe-three-tier-dataplane](2026-12-14-moe-three-tier-dataplane/README.md) | Three-tier Mixture-of-Experts dataplane: CPU-vs-PCIe batch crossover (`E4`), oversubscribed `io_uring` `ReadFixed` vs. `mmap` NVMe paging (`E5`), and hybrid MoE vs. pure-VRAM dense serving (`E6`) | Hardware results (`E4` to `E6`) landed with [ADR 0035](../adr/0035-moe-expert-tiering-and-crossover.md) and [Slice 26](../plans/slices/26-moe-expert-tiering-and-research.md) |
| [2026-12-14-moe-real-routing-and-lookahead](2026-12-14-moe-real-routing-and-lookahead/README.md) | Real-model MoE routing: per-expert versus whole-layer placement (`E11`), router look-ahead prefetch (`E12`), real-kernel CPU-versus-PCIe crossover (`E13`), and cold-tier skip, precision, and self-draft policies (`E14`) | Hardware results (`E11` to `E14`) recorded against [ADR 0035](../adr/0035-moe-expert-tiering-and-crossover.md); synthetic-trace placement claims falsified |

## Layout

Each snapshot is one directory named by date and topic.

| Path | Contents | Mutable |
| --- | --- | --- |
| `snapshot/` | The bundle exactly as received, with its `MANIFEST.sha256`. A flat directory of regular files: no symlinks, subdirectories, or special files | Never. A revision is a new dated directory |
| `README.md` | What the bundle claims, what was verified on import, what holds against the repository, what conflicts with the specification, and where each result went | Yes |
| `grounding-plan.md` | The experiments to run before the affected semantics are frozen, in dependency order | Yes, until the phase closes |
| `results/` | One record per executed experiment: toolchain, bounds, what was and was not established, and the decision it feeds | Append only |

Verify a snapshot before trusting it. The command checks the manifest, parses the graph strictly, runs the referential checks and negative controls, and validates every record against the snapshot's schema ([ADR 0003](../adr/0003-xtask-tooling-crate.md)):

```sh
cargo xtask research verify docs/research/<snapshot>/snapshot   # one snapshot, full report
cargo xtask research verify-all docs/research                   # every snapshot, as CI runs it
```

`cargo test --workspace` runs the same checks through the same `verify_snapshot` function, so a snapshot that stops verifying fails the build. There is no weaker mode: a symlink, subdirectory, special file, or unreadable entry fails before anything is hashed, a missing, empty, malformed, or incomplete manifest fails, and so does any stage after it. Each failure carries a stable code, for example `[uncovered-file]` or `[json-duplicate-key]`. CI also runs `cargo xtask research frozen` on every push and pull request, against the base branch, the default branch's previous head, or the default branch: a file added to, changed in, removed from, or retyped in a snapshot that existed there fails, because matching checksums cannot tell an accepted manifest from a rewritten one. A new dated snapshot directory is allowed.

The snapshot directories are excluded from the prose and Markdown linters. Their text is evidence, and editing evidence to satisfy a style rule would falsify the checksums.

## Reading a Snapshot

The 2026-09-28 bundle is a property graph in newline-delimited JSON (NDJSON), one record per line, with a JSON Schema and a validator beside it. Later snapshots may use other formats; the rules below apply to all of them.

- **Weights are editorial.** An importance or salience score is a reviewer's ordinal judgment, useful for deciding what to read first. It is not evidence, probability, or a benchmark result.
- **Review order is a command away.** `cargo xtask research list docs/research/<snapshot>/snapshot` prints the recommendations by salience, then importance, with disposition and phase.
- **Disposition decides what a recommendation is for.** `adopt_direction` is a proposal to build toward. `trial` and `research_required` are questions with a suggested experiment. `defer_until_measured` is explicitly not a current dependency. A high score with the wrong disposition is not an instruction.
- **Proposed is not executed.** An experiment node describes a test. Its `execution_status` says whether the test ran. Until a record exists under `results/`, nothing in a snapshot has been demonstrated on Nomos code.
- **Vocabulary stays the specification's.** A snapshot may coin terms to make an argument. The repository documents use spec §3 vocabulary, and a new term enters the vocabulary only through an ADR.
