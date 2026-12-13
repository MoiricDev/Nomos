# X-33 Formal Proof Portfolio (`LeonardoFormal`)

Self-contained, offline Lean 4.24.0 (`Lake 5.0.0-src+797c613`) Lake project mechanizing the five core Leonardo verification obligations from Astra's research grounding specification with zero external dependencies, zero `sorry`, and zero non-kernel axioms.

## Modules and Theorems

| Module | Theorem | Mechanized Claim |
| --- | --- | --- |
| [Authority.lean](LeonardoFormal/Authority.lean) | `LeonardoFormal.proposal_preserves_authority` | Every accepted `ProposalFrame` keeps `specRoot`, `authorizingKeys`, `loweringRegistry`, and `gatePolicy` identical; only a separately typed `.amendment` event with matching `oldSpecRoot` and an authorized key in `authorizingKeys` can alter authority. Includes non-vacuity acceptance and rejection examples. |
| [RevisionDag.lean](LeonardoFormal/RevisionDag.lean) | `LeonardoFormal.commit_sound_at_revision` | Any successful `admitCommit` returns a node with exact `expectedParents`, `specRoot`, live support at `epoch`, checked `validStep`, strictly decreasing parent `height`s, and preserves `DagInvariant`. Includes `dag_topological_induction`, finite-horizon `commit_sequence_preserves_invariant`, `merge_rejects_conflicting_branches`, and the concrete diamond branch-merge double-spend countermodel (`branch_merge_double_spend_rejected`). |
| [Withdrawal.lean](LeonardoFormal/Withdrawal.lean) | `LeonardoFormal.withdrawal_closure` | Exact fixed-point law `Live_R(v) = (v ∉ R) ∧ ∃ H ∈ H(v), ∀ p ∈ H, Live_R(p)` over disjunctive-conjunctive support DAGs, antitonicity of live sets / monotonicity of `closeRevoked`, extensivity & idempotence (`closeRevoked (closeRevoked R) = closeRevoked R`), and equivalence between regional reverse-dependency recomputation (`revDepRegion`) and global recomputation. Includes `diamond_disjunctive_survival`. |
| [DiffLattice.lean](LeonardoFormal/DiffLattice.lean) | `LeonardoFormal.diff_classifies` | Exact bi-implication between `(Q+, Q-)` outcomes and `{equivalent, strictRefinement, strictRelaxation, incomparable}` on frozen reachable domain `D`, sound retention of directional inclusions and witnesses for `inconclusive` reports, and exhaustive kernel verification (`diff_256_pairs_check`) of all 256 ordered subset pairs on 4 observables (`16 / 65 / 65 / 110`). |
| [CircuitLowering.lean](LeonardoFormal/CircuitLowering.lean) | `LeonardoFormal.lowering_reflects_observables` | Existence and uniqueness of the auxiliary extension `z` satisfying `Defs (lowerExpr e) u z`, exact reflection `evalExpr u e = b ↔ ∃ z, Defs (lowerExpr e) u z ∧ wireVal u z (lowerExpr e).root = b`, arbitrary acyclic circuit soundness (`aux_extension_exists_unique`, `circuit_reflects_observables`), Tseitin CNF correspondence (`cnf_reflects_defs`), rewrite equivalence, and unused-auxiliary checks. |

## Build and Independent Axiom Audit

All Lean builds and audits run offline inside Violet's serialized bounded worker (`flock /data/violet/swarm-worker.lock ./workflow/run-cpu` or `./workflow/run-queued`).

```sh
# Build the pinned Lean 4.24.0 package offline
flock /data/violet/swarm-worker.lock ./workflow/run-cpu -- \
  /home/kmosoti/.elan/bin/lake --dir experiments/X-33/formal build

# Run the isolated signature + #print axioms + 2 negative-control auditor
flock /data/violet/swarm-worker.lock ./workflow/run-cpu \
  --receipt /data/violet/x33-runs/formal-audit-worker.json -- \
  python3 -B experiments/X-33/formal/audit_axioms.py \
  --json-out /data/violet/x33-runs/formal-audit-report.json
```

`audit_axioms.py` verifies:
1. Exact toolchain pin (`leanprover/lean4:v4.24.0`) and offline `lake build` with zero `sorry` warnings.
2. An isolated temporary Lean file (`AuditCheck.lean`) importing `LeonardoFormal`, type-checking exact pinned `example` signatures for all 5 theorems, and collecting `#print axioms` output.
3. Rejection of `sorryAx` and any axiom outside standard Lean kernel axioms (`propext`, `Classical.choice`, `Quot.sound`).
4. Two negative controls in temporary copies:
   - `mutated_false_statement`: mutates `proposal_preserves_authority` so `s'.authority.specRoot ≠ s.authority.specRoot`; asserts auditing fails.
   - `sorry_tainted_proof`: replaces the proof of `withdrawal_closure` with `by sorry`; asserts `sorryAx` is detected and auditing fails.
