# Nomos Documentation

| Document | Contents |
| --- | --- |
| [PROJECT-SPEC.md](PROJECT-SPEC.md) | The specification: model, semantics, invariants, and phases |
| [architecture/](architecture/) | System components, hexagonal layout, and runtime flows |
| [formal/](formal/) | Algorithms, invariants, and proof sketches |
| [adr/](adr/) | Architecture decision records |
| [plans/](plans/) | Plans for the phases of spec §55 after the grounding plan: milestones, experiments, and exit criteria; [plans/slices/](plans/slices/) holds the slice cards (ADR 0022) |
| [research/](research/) | Dated research snapshots, their evaluation against the repository, and the experiments they propose |
| [style/](style/) | Prose style specification and linting |
| [operator-guide.md](operator-guide.md) | Install the Cell, author a Canon, and run it |
| [CANON.md](CANON.md) | Canon: what is decided, the compilation pipeline, and the open questions |
| [PROTOCOL.md](PROTOCOL.md) | Loom ↔ Cell control protocol (not yet written) |
| [security-model.md](security-model.md) | The Phase 1 security model: assets, trust boundaries, and non-goals |
| [release-process.md](release-process.md) | How a release is admitted, built, and published |

## Building

The toolchain is pinned to the version in `rust-toolchain.toml`, and rustup installs it automatically.

```sh
cargo check  --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt    --all --check
cargo test   --workspace
```

Development tooling runs as `cargo xtask <command>` ([ADR 0003](adr/0003-xtask-tooling-crate.md)). `cargo xtask research verify docs/research/<snapshot>/snapshot` verifies a research snapshot.
