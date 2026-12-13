# Slices

A slice delivers one capability through the hexagon layers it needs and no others ([ADR 0022](../../adr/0022-hexagon-slices-and-complexity-evidence.md)). Each slice has a card here, named `<nn>-<name>.md`, written before its code. Copy [TEMPLATE.md](TEMPLATE.md).

A card is the scope of the work. A task that names a slice is the ask for the layers its card marks, and only those. A layer the card marks *untouched* stays untouched; if the work turns out to need it, the card changes first, in its own commit, and the reviewer sees why.

## How a Slice Lands

One slice is one stacked `jj` pull request on the bookmark `stack/<release>/<nn>-<name>`. Its commits run from the inside out, one layer per commit, and each passes every gate on its own:

1. Oracle and specification: the ADR, the capability-registry entry, and the oracle tests. These carry their `Trust-Boundary:` lines.
2. Core.
3. Port.
4. App.
5. Adapter.
6. Bin.
7. Deletion of the code the slice supersedes.

A commit that would mix two layers is two commits.

## Index

| Card | Capability | Status |
| --- | --- | --- |
| [00-governance-and-toolchain.md](00-governance-and-toolchain.md) | Phase 0 slice governance, templates, `develop` ruleset, and Rust 1.100.1 toolchain uplift | In progress |
| [01-tooling-and-capabilities.md](01-tooling-and-capabilities.md) | Capability registry, xtask verifiers, Jujutsu config, and Nix modules | In progress |
