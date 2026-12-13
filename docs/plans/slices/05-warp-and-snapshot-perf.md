# Slice 05: Indexed Warp Graph and Deterministic Scaling

- **Status.** In progress
- **Bookmark.** `stack/v0.3.0-alpha.1/05-warp-and-snapshot-perf`
- **Issue.** none

## Goal

Eliminate the $O(|V| \cdot |E|)$ scans in `crates/core/nomos-warp` by pre-indexing outgoing and incoming adjacency lists once during `Graph::compile` and computing each pending vertex's frontier resolution in a single pass over its incoming edges without per-vertex `Vec` allocations. Verify deterministic linear scaling across doubling DAG sizes with a counting allocator (`stats_alloc`).

## Layers

| Layer | Module | Change |
| --- | --- | --- |
| Core | `crates/core/nomos-warp/src/graph.rs`, `crates/core/nomos-warp/src/frontier.rs` | Pre-index incoming and outgoing adjacency lists in `Graph::compile`; compute `kahn`, `edges_into`, and `frontier` over indexed edges without per-vertex `Vec` allocations |
| Port | | Untouched |
| App | | Untouched |
| Adapter | | Untouched |
| Bin | | Untouched |

## Reuses

| Capability | Owner | Use |
| --- | --- | --- |
| Deterministic topological ordering | `crates/core/nomos-warp/src/graph.rs` | Canonical `BTreeMap` resource ordering and `BTreeSet` queue tie-breaking |
| Edge and group truth tables | `crates/core/nomos-warp/src/frontier.rs` | `resolve_requires`, `resolve_after`, `resolve_group`, and `resolve_vertex` |

## Owns

| Capability | Owner | Forbidden elsewhere |
| --- | --- | --- |
| Indexed Warp adjacency and single-pass frontier | `crates/core/nomos-warp/src/graph.rs`, `crates/core/nomos-warp/src/frontier.rs` | Linear edge-list scans per vertex in `kahn` or `frontier` |

## Oracle

- `crates/core/nomos-warp/tests/laws.rs` (reference-evaluator equivalence and input-permutation invariance).
- `crates/core/nomos-warp/tests/scaling_complexity.rs` (deterministic allocation and operation scaling across doubling DAG sizes $s = 64, 128, 256, 512$ under `stats_alloc`).
- `cargo xtask mutants semantic` (`SM-WARP-001` through `SM-WARP-007`).

## Complexity

| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `Graph::compile` | $O(\lvert V \rvert \log \lvert V \rvert + \lvert E \rvert)$ (for bounded degree; $O((\lvert V \rvert + \lvert E \rvert)\log \lvert V \rvert)$ general) | $O(\lvert V \rvert + \lvert E \rvert)$ | Yes | Proof + deterministic scaling (`stats_alloc`) |
| `kahn` | $O(\lvert V \rvert \log \lvert V \rvert + \lvert E \rvert)$ | $O(\lvert V \rvert)$ | Yes | Proof + deterministic scaling (`stats_alloc`) |
| `Graph::edges_into` | $O(\log \lvert V \rvert + \mathrm{indeg}(v))$ | $O(1)$ | No | Proof |
| `frontier` | $O(\lvert V \rvert \log \lvert V \rvert + \lvert E \rvert)$ | $O(\lvert V \rvert)$ | Yes | Proof + deterministic scaling (`stats_alloc`) |

## ADRs and Trust-Boundary Commits

- `Trust-Boundary: verifier`: `crates/core/nomos-warp/tests/scaling_complexity.rs` and `tests/semantic-mutants/patches/SM-WARP-003.diff`.

## Deletes

- Removes repeated `edges.iter().filter(...)` scans in `kahn` and `edges_into` and per-vertex `Vec` filter allocations in `frontier`.

## Depends On

- Slice 00 (`stack/v0.3.0-alpha.1/00-governance-and-toolchain`).

## Unchecked

- Part B of Slice 05 (`nomos-app` kernel `step` incremental snapshot space bound) is deferred to a separate task.
