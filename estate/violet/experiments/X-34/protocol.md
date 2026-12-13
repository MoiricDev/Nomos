# Study X-34 Protocol: CPU Oracle Search-Headroom Screen

**Preregistered screen revision 1 (pre-run freeze).** Primary workstation: `fedora-blade` (`--physical-cores 4`, 16 GB worker RAM cap, zero swap, CPU-only via `./workflow/run-queued` / `./workflow/run-cpu`). Unprivileged replication spec: [G15 Isolation Spec](g15-isolation-spec.md).

## 1. Research Question

On canonical versioned dependency and resource-cap resolution problems with frozen deterministic pre-reduction leaving $K = 6$ legal post-reduction top-level choices, does an oracle choice selector over identical exact solver continuations improve timely original-instance certified completion rate by at least **+0.05** over the strongest cheap/native incumbent within a **2,000 ms** warm primary deadline?

## 2. Cohorts and Strata

Each cohort contains **64 independent clusters** drawn with disjoint keyed seeds and non-overlapping parameterization (`dev`: 64 clusters, `confirm`: 64 disjoint clusters with shifted package scale/cap `48` vs `42` and shifted trap complexity; `train`: 64 separate clusters used only if the conditional learnability gate triggers):

- **Stratum A — `forced_chain` (16 clusters/cohort):** Long versioned dependency implication chains with shallow multi-clause incompatibilities; tests zero-degradation on easy propagation roots.
- **Stratum B — `checked_unsat` (16 clusters/cohort):** Unsatisfiable dependency/resource/pigeonhole cores across all 6 choices requiring complete end-to-end UNSAT proof generation (`varisat 0.2.2`) and independent verification (`varisat-checker 0.2.2` with `ProofTranscriptProcessor` registered before loading clauses).
- **Stratum C — `phase_transition_hard` (32 clusters/cohort):** `ExactlyOne` 6-choice dependency resolution mixing planted phase-transition satisfiable subgraphs (~4.2x clause density) with hard trap UNSAT dependency subsystems and tight `ResourceCap` constraints. On 75% of roots, immediate root package cost anti-correlates with transitive validity.

## 3. Arms and Exact Cost Accounting

Every arm is timed end-to-end from available structured `OriginalProblem` + `LoweringBinding` through deterministic pre-reduction (where applicable), solver execution, independent proof checking (`varisat-checker`) or lifted original-constraint evaluation (`lifted_evaluate`):

1. **`B0-cdcl`:** Direct `varisat 0.2.2` CDCL on the full unreduced CNF + `varisat-checker` / lifted original evaluation.
2. **`B0-reduced`:** Frozen deterministic pre-reducer (`reduce_cnf`) followed by `varisat` on residual + proof/lifted check.
3. **`H-cheap`:** Pre-reducer + cheap myopic heuristic picking $\arg\min_k \text{root\_cost}[k]$ + exact two-stage continuation (`L_k`, then fallback `~L_k` if refuted).
4. **`Oracle-menu`:** Computes $y^*_{i, B} = \max_{k \in 0..5} \mathbb{1}[\text{certified with } t_{\text{prep}} + t_{\text{overhead}} + t_{\text{solve+verify}}(k) \le B]$, charging measured 1-call feature extraction & scoring overhead $t_{\text{overhead}}$ on every root.
5. **Conditional Learnability Gate:** Triggered **only if** on `dev` at $B = 2{,}000\text{ ms}$, `Oracle-menu - max(B0-cdcl, B0-reduced, H-cheap) >= +0.05`:
   - **`S-linear`:** L2-regularized linear utility ranker over 6 post-reduction structural features (`cost_ratio`, `var_norm`, `clause_alpha`, `conflict_density`, `slack`, `up_yield`), fitted exclusively on the separate 64 `train` clusters and frozen before touching `dev` or `confirm`.
   - **`S-sham`:** Equal-cost shuffled-advice control computing the exact same features and linear dot product, then permuting scores deterministically across the 6 legal choices.

## 4. Timing Blocks, Curve, and Decision Rule

- **Cold start:** Measured separately on the initial uncached pass before warm blocks.
- **Warm blocks:** Counterbalanced forward/reversed arm ordering across clusters at the **2,000 ms** primary deadline, plus latency curve at **250 ms, 500 ms, 2,000 ms, and 10,000 ms**.
- **Close rule:** If dev `Oracle-menu` fails to clear **+0.05** over `max(B0-cdcl, B0-reduced, H-cheap)`, close this ordering interface and keep the cheap/native incumbent.
