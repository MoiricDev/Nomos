# Complexity Evidence

A change that adds or alters an algorithm states what it costs in time and space, and backs the statement with evidence that does not come from the statement itself. This document defines the cost model, what a change declares, which evidence counts, and what does not. [ADR 0022](../adr/0022-hexagon-slices-and-complexity-evidence.md) makes it binding.

The reason is concrete. [warp.md](warp.md) states that topological ordering costs $O(|V|\log|V| + |E|)$. An audit of `main` at `ebdb9920` found that `Graph::kahn` scans every edge for each vertex it pops, and that the execution frontier repeats that scan three times per vertex: $O(|V| \cdot |E|)$ per frontier. The documented bound and the code disagreed, and nothing checked. Complexity is a property of the implementation, so it needs the same treatment as any other property: a claim, an oracle, and a record.

## Cost Model

**Size variables are named from the domain.** A bound is a function of variables that mean something in Nomos. A bare $n$ is not a size variable.

| Variable | Meaning |
| --- | --- |
| $\lvert V \rvert$, $\lvert E \rvert$ | Actions and dependency edges of a Warp graph |
| $\lvert C \rvert$ | Conditions in a Canon |
| $\lvert O \rvert$ | Observations in one Trace |
| $\lvert J \rvert$ | Events in a journal or Event Log |
| $\lvert P \rvert$ | Peers in a mesh Canon |
| $\lvert R \rvert$ | Cloud resources in one audit listing |
| $b$ | Bytes of a payload, artifact, or encoded record |
| $k$ | A key length, when keys are compared by content |
| $\lvert e \rvert$ | Byte length of an `amd-pstate-epp` sysfs preference string |

A change that needs another variable defines it in its declaration.

**Time** is the worst-case count of elementary operations as a function of the size variables. An amortized bound says *amortized*, and says over what sequence. Ordered maps are the rule wherever determinism matters (rule 7), so their logarithmic factors appear in the bound, and so does the $k$ of a key comparison when keys are strings.

**Space** is the peak auxiliary heap: bytes allocated beyond the inputs the caller owns and the output the function returns. A function that must not allocate on its steady-state path says so, and that claim is checked by allocation count, not by argument alone.

**Ports state a cost contract,** not an algorithm: how many I/O operations one call performs (for example, *one RPC*) and the in-memory cost around it (for example, $O(b)$ to decode the response). An adapter that hides a retry or poll loop behind a single port method breaks the contract, because the count is no longer one.

## What a Change Declares

A pull request carries one row for each function it adds or changes in `crates/core/`, `crates/app/`, and `crates/adapters/`, and one row for each port method it adds or changes.

| Field | Content |
| --- | --- |
| Function | Path to the symbol |
| Layer | core, port, app, adapter, or bin |
| Time | The bound, in named variables |
| Auxiliary space | The bound, in named variables |
| Steady-state allocations | A count, or *not on a hot path* |
| Previous bound | The bound before the change, or *new* |
| Formal bound | The bound in `docs/formal/`, if one exists, or *none* |
| Evidence | Which of the kinds below, and where the record is |

Composition roots in `crates/bin/` and functions whose cost is one I/O operation plus a linear copy may be marked *exempt*, with the reason in one line. Exemption is a declaration, and a reviewer can reject it.

## Hot Paths

A hot path runs once per input, per Observation, per Action, per Event, or per packet. Its declaration needs a written argument **and** deterministic evidence. Everything else needs the argument. The hot paths today:

- The kernel `step` and its transition helpers.
- Assessment of a Condition against an Observation.
- Warp `compile`, topological ordering, and frontier computation.
- The Event Log fold and any replay of a journal.
- The offload `step` and budget admission, once they exist.
- The mesh peer-set and address derivation, once they exist.
- Post-Von-Neumann cold-slab admission (`ColdSlabAdmission::evaluate`: $O(1)$ time, $O(1)$ auxiliary space, zero heap allocations), persistent megakernel occupancy guard (`MegakernelOccupancyGuard::evaluate`: $O(1)$ time, $O(1)$ auxiliary space, zero heap allocations), and dynamic edge silicon governor (`EdgeSiliconGovernor::step`: $O(\lvert e \rvert)$ time, $O(1)$ auxiliary space, zero heap allocations).
- Many-body silicon interference guard (`ManyBodyInterferenceGuard::evaluate`: $O(1)$ time, $O(1)$ auxiliary space, zero heap allocations) and three-pipe Mixture-of-Experts (MoE) expert admission (`admit_three_pipe_experts`: $O(1)$ time, $O(1)$ auxiliary space, zero heap allocations).
- Authenticated private-mesh serving endpoint admission (`classify_bind_address` and `MeshEndpointAdmission::evaluate`: $O(1)$ time, $O(1)$ auxiliary space, zero heap allocations).
- Moiric promotion ratchet and public Realms custody admission (`MoiricRatchetAndRealmCustody::evaluate`: $O(1)$ time, $O(1)$ auxiliary space, zero heap allocations).

A change that makes a function a hot path adds it to this list, which is a `Trust-Boundary: specification` change.

## Evidence

In order of strength. A declaration names the strongest kind it has.

1. **Proof.** A written argument: the loop structure, the invariant that bounds each loop, and the amortization when there is one. It cites the lines it argues about. When `docs/formal/` states a bound for the same function, the argument either meets that bound or says that the code does not, and the gap becomes a Known Gap in that document.
2. **Deterministic scaling relation.** The function runs on inputs of size $s, 2s, 4s, 8s$ built by a fixed generator, and a deterministic cost is measured at each size. The cost is either an allocation count and peak heap from a counting allocator, or an instruction count. Wall time is never this kind of evidence, because it is noisy. The relation is metamorphic: for a declared bound $f$, the ratio between consecutive sizes must not exceed $\frac{f(2^{i+1}s)}{f(2^{i}s)} \cdot (1 + \varepsilon)$. $\varepsilon$ and the sizes are part of the verifier policy, not of the change, so a change cannot widen its own tolerance.
3. **Before and after.** The same deterministic costs, measured at the base commit and at the head, for every changed hot-path function. It shows direction, not a bound.

A run of kind 2 or 3 counts when a receipt records it (`cargo xtask receipts record`). A row without a receipt says *not run*.

## What Is Not Evidence

- A measurement at one size.
- Wall time, from any benchmark.
- A bound with no named variables.
- A bound copied from `docs/formal/` with no argument about the code.
- A scaling run whose generator, sizes, or tolerance were chosen by the change being judged.

## Worsening a Bound

A change may raise a bound. It says so in the declaration, gives the reason, and names the hot paths affected. Raising a hot-path bound needs the owner's approval in the pull request. Raising the bound in `docs/formal/` to match the code is a weakening under rule 11: it is its own `Trust-Boundary: specification` commit, and the message says what it weakens.

## Tooling Status

`cargo xtask complexity` does not exist yet. It is the work of slice S01 in the consolidation plan, along with `cargo xtask check-change-template`, which will read the pull request's declaration in CI. Until both land, the declaration and the argument are required and checked in review, and deterministic evidence reads *not run*. That is an honest gap, and it is listed here so nobody mistakes the template for a gate.

## Known Gaps

- **Warp.** The bound in [warp.md](warp.md) is $O(|V|\log|V| + |E|)$; the code at `ebdb9920` is $O(|V| \cdot |E|)$ per frontier (`crates/core/nomos-warp/src/graph.rs`, `frontier.rs`). Slice S05 owes the fix and the scaling record.
- **Kernel step.** `step` clones the whole snapshot on every input, so its auxiliary space is the size of the snapshot rather than the size of the change. Slice S05 owes the fix.
