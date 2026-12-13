# Study X-38 Protocol: Subsecond (250-500 ms) Leonardo-R Solver-Policy Reopen

**Preregistered protocol revision 1 (pre-run freeze, written prior to executing `train`, `dev`, or `confirm`).**
Primary workstation: `fedora-blade` (`--physical-cores 4`, 16 GB worker RAM cap, zero swap, CPU-only via `./workflow/run-queued`).

## 1. Scientific Motivation and Research Question

Study X-34 proved `0` oracle search headroom at a `2,000 ms` warm deadline (`Oracle-menu = 1.0000` vs `max(B0-cdcl, B0-reduced, H-cheap) = 1.0000`), closing the ordering interface at `2,000 ms`. However, X-34's preregistered latency curve revealed substantial subsecond oracle headroom on the exact same problem distribution:

- At **`250 ms`**: `dev` `B0-cdcl = 0.8281`, `B0-reduced = 0.8594`, `H-cheap = 0.8750` vs `Oracle-menu = 1.0000` (`+12.50 pp`); `confirm` `B0-cdcl = 0.8438`, `B0-reduced = 0.8906`, `H-cheap = 0.8750` vs `Oracle-menu = 1.0000` (`+10.94 pp`).
- At **`500 ms`**: `dev` `B0-reduced = 0.8750`, `H-cheap = 0.8750`, `B0-cdcl = 0.9062` vs `Oracle-menu = 1.0000` (`+9.38 pp`); `confirm` `B0-cdcl = 0.8906`, `B0-reduced = 0.8906`, `H-cheap = 0.8750` vs `Oracle-menu = 1.0000` (`+10.94 pp`).

**Research Question:** On canonical X-34 versioned dependency and resource-cap resolution problems with $K = 6$ post-reduction legal choices, can a fast pure-Rust solver-policy selector (`crates/leonardo-r`) combining 2-hop bipartite variable-clause graph features and deterministic 1-step Boolean Constraint Propagation (BCP) lookahead capture **`>= +0.05`** paired certified-completion gain at **`250 ms` OR `500 ms`** over `max(B0-cdcl, B0-reduced, H-cheap)` with `0` soundness regressions and `p95 < 25 ms` selector overhead — and does a learned ranker (`R-linear` or `R-gnn-mlp`) outperform both a strong deterministic BCP baseline (`H-bcp`) and an equal-cost permuted sham control (`R-sham`)?

## 2. Cohorts, Exact X-34 Parity, and Zero-Overlap Isolation

All cohorts are deterministically generated in pure Rust (`crates/leonardo-r/src/dataset.rs`):

| Cohort | N Clusters | Base Seed | `confirm_shift` | Strata (`forced_chain` / `checked_unsat` / `phase_transition_hard`) | Role |
| --- | ---: | --- | --- | --- | --- |
| `train` | 128 | `0x387A_2026_1124` | `false` (`cap=42`, `n_sub=24`) | 32 / 32 / 64 | Exclusive training split for `FeatureScaler`, `R-linear`, and `R-gnn-mlp` |
| `dev` | 64 | `0xDE00_2026_1124` | `false` (`cap=42`, `n_sub=24`) | 16 / 16 / 32 | Exact X-34 `dev` parity; pre-confirm model nomination |
| `confirm` | 64 | `0xC0AF_2026_1124` | `true` (`cap=48`, `n_sub=28`) | 16 / 16 / 32 | Exact X-34 `confirm` parity; strictly untouched until `confirm_nomination.json` is frozen |

**Verification invariants enforced by automated unit tests:**
1. Exact per-cluster SHA-256 parity of canonical `(OriginalProblem, LoweringBinding, choice_vars, root_costs)` for all 64 `dev` and 64 `confirm` clusters compiled directly against `xtask/src/x34_gen.rs`.
2. Strictly zero SHA-256 overlap across all 256 clusters (`train ∩ dev = ∅`, `train ∩ confirm = ∅`, `dev ∩ confirm = ∅`).
3. `confirm_shift = true` (`cap=48`, `n_sub=28`) is held out of both `train` and `dev` to evaluate genuine scale-shift generalization.

## 3. Pure-Rust Architecture (`crates/leonardo-r`)

`crates/leonardo-r` is implemented in pure offline Rust 1.100.0 (edition 2024), `#![forbid(unsafe_code)]` in every `.rs` file, hard `<= 350` LOC per file, using only workspace dependencies already locked in `Cargo.lock` (`leonardo-core`, `leonardo-verify`, `serde`, `serde_json`).

### 3.1 2-Hop Bipartite Variable-Clause Graph + 1-Step BCP Feature Extractor (`D = 16`)

From the post-reduction CNF (`reduce_cnf`) and `OriginalProblem`, a literal-occurrence index is built once per root. For each legal choice $k \in \{0, \dots, 5\}$ with literal $L_k = +v_k$, we extract 16 normalized domain-general features:

**Structural & 2-Hop Bipartite Graph Features (12):**
1. `cost_ratio`: `root_cost[k] / max_cap`.
2. `residual_degree`: `(pos_deg[v_k] + neg_deg[v_k]) / 100.0`, clamped to `4.0`.
3. `neg_clause_count_norm`: count of residual clauses containing `-L_k` divided by `100.0`, clamped to `4.0`.
4. `polarity_balance`: `(pos_deg[v_k] + 1.0) / (pos_deg[v_k] + neg_deg[v_k] + 2.0)`.
5. `hop1_clause_avg_len`: mean length of `-L_k`-guarded residual clauses divided by `8.0`.
6. `hop1_binary_ratio`: fraction of `-L_k`-guarded clauses with length `<= 3` (shrinking to `<= 2` when `L_k = true`).
7. `hop1_ternary_ratio`: fraction of `-L_k`-guarded clauses with length `== 4` (shrinking to `3` when `L_k = true`).
8. `hop1_long_ratio`: fraction of `-L_k`-guarded clauses with length `>= 5` (shrinking to `>= 4` when `L_k = true`).
9. `hop1_horn_ratio`: fraction of `-L_k`-guarded clauses that are Horn (`<= 1` positive literal) after removing `-L_k`.
10. `hop1_neighbor_polarity`: mean positive-literal fraction among non-guard literals in `-L_k`-guarded clauses.
11. `hop2_neighbor_clause_density`: 2-hop Var->Clause->Var->Clause mean residual degree of 1-hop neighbor variables divided by `20.0`, clamped to `4.0`.
12. `hop2_neighbor_horn_density`: 2-hop mean Horn-clause incidence fraction across 1-hop neighbor variables.

**Deterministic 1-Step BCP Lookahead Probe under `L_k = true` (4):**
13. `bcp_conflict_detected`: `1.0` if unit propagation under `L_k = true` derives an empty clause / forced contradiction, else `0.0`.
14. `bcp_unit_props_norm`: `(unit_props_count / 32.0).min(4.0)` where `unit_props_count` counts implied unit literals beyond `L_k`.
15. `bcp_satisfied_clauses_ratio`: fraction of residual clauses satisfied under the BCP partial assignment.
16. `bcp_residual_binary_delta`: `(post_bcp_binary_clauses - pre_bcp_binary_clauses) / total_residual_clauses.max(1)`.

### 3.2 Evaluated Arms

Every choice-selecting arm uses the exact same complete two-stage verified continuation (`L_k` first, then fallback `~L_k` + `verify_full_unsat` if refuted) as X-34, ensuring zero loss of completeness or soundness:

1. **`B0-cdcl`:** Direct `varisat 0.2.2` CDCL on lowered CNF + lifted evaluation / `varisat-checker`.
2. **`B0-reduced`:** Frozen `reduce_cnf` + `varisat` on residual + lifted evaluation / `varisat-checker`.
3. **`H-cheap`:** `reduce_cnf` + $\arg\min_k \text{root\_cost}[k]$ continuation.
4. **`H-bcp` (Deterministic Strong Non-Learned Baseline):** Ranks choices strictly without learned weights by:
   $$s_{\text{bcp}}(k) = -1000.0 \cdot \text{conflict}_k + \text{unit\_props\_norm}_k + \text{sat\_ratio}_k - \text{cost\_ratio}_k$$
   (conflict avoidance first, then max propagation & clause reduction minus cost; deterministic lowest-index tie-break).
5. **`R-linear` (Learned Arm 1):** Z-standardized 16-feature linear ranker trained strictly on `train` (N=128) oracle labels using deterministic L2-regularized (`lambda = 1e-2`) pairwise Bradley-Terry ranking loss (`lr = 0.05`, `epochs = 400`).
6. **`R-gnn-mlp` (Learned Arm 2):** Pure-Rust 2-layer message-passing / MLP ranker mapping the 16-dim 2-hop bipartite + BCP embedding through `Linear(16, 16) -> ReLU -> Linear(16, 1)` with deterministic seeded Xavier initialization, trained strictly on `train` (N=128) with exact analytic backpropagation, pairwise Bradley-Terry loss, and L2 weight decay (`lambda = 1e-2`, `lr = 0.03`, `epochs = 500`).
7. **`R-sham` (Mandatory Equal-Cost Sham Control):** Computes the exact same features and learned forward pass as the active learned model, then applies a deterministic non-identity cyclic shift `(k + shift) % 6` (`shift = ((sham_seed ^ (cluster_id + 1)) % 5) + 1`).
8. **`Oracle-menu`:** Evaluates all $k \in \{0, \dots, 5\}$, charging real measured 2-hop + BCP + `R-gnn-mlp` selector overhead on every root, and takes $\max_k \mathbb{1}[\text{certified}_k \land t_k \le B]$.

### 3.3 Training Utility Labels (`train` N=128 Only)

On each `train` cluster, each choice $k \in \{0, \dots, 5\}$ is executed up to `1,000 ms` cutoff. Choice utility combines subsecond certification tier and speed margin:
- Certified within `250 ms`: $u_k = 2.0 + (1.0 - t_k / 250.0)$
- Else certified within `500 ms`: $u_k = 1.0 + (1.0 - t_k / 500.0)$
- Else certified within `1,000 ms`: $u_k = 0.2 \cdot (1.0 - t_k / 1000.0)$
- Else: $u_k = 0.0$

Ordered pairs $(a, b)$ within each cluster with $u_a - u_b > 0.15$ receive Bradley-Terry pairwise weight $\min(u_a - u_b, 2.0)$.

## 4. Timing Design, Blocks, and Statistical Tests

- **Cold start:** Measured separately on the initial 4 clusters prior to warm blocks.
- **Warm blocks:** 2 counterbalanced interleaved timing blocks per cohort on `--physical-cores 4` via `./workflow/run-queued` (block 1 alternates forward/reversed arm order across even/odd clusters; block 2 flips every cluster's arm order). Every arm runs with a `2,000 ms` solver cutoff so `elapsed_ms` directly yields the full latency curve at **`100 ms`, `250 ms` (primary), `500 ms` (primary), and `2,000 ms`**, with end-to-end wall-clock accounting (`prep + selector_overhead + solve + verify <= deadline`).
- **Diagnostics:** Report `block_flips` at `250 ms` and `500 ms`, selector `overhead_ms` mean & p95, cold start time, block durations, and per-stratum breakdowns at `250 ms` and `500 ms`.
- **Paired inference across $N = 64$ independent clusters:**
  - Cluster-level score $y_{A, i}(B) = \frac{1}{2}(\text{pass}_{\text{b1}} + \text{pass}_{\text{b2}}) \in \{0, 0.5, 1\}$.
  - Paired difference $d_i = y_{A, i} - y_{C, i}$.
  - **Exact one-sided binomial sign test** over discordant clusters ($n_+ = \#\{d_i > 0\}$, $n_- = \#\{d_i < 0\}$, $m = n_+ + n_-$, $p = \sum_{j=n_+}^{m} \binom{m}{j} 2^{-m}$).
  - **95% paired bootstrap CI** with `10,000` deterministic resamples over the $N = 64$ clusters.

## 5. Pre-Confirm Nomination and Promotion Gate

1. **Staged Isolation:** Separate worker commands and receipts for `train` -> `eval-dev` -> `eval-confirm` -> `report`.
2. **Pre-Confirm Nomination:** After `eval-dev`, select the single best learned arm (`R-linear` vs `R-gnn-mlp`) by highest `dev` certified rate at **`250 ms`** (primary), tie-breaking by **`500 ms`** certified rate, then lower `p95` selector overhead, then `R-gnn-mlp` on exact tie. Freeze its weights SHA-256 and nomination record into `/data/violet/x38-runs/confirm_nomination.json` **before** launching `eval-confirm`. `eval-confirm` verifies weights SHA-256 parity against `confirm_nomination.json`.
3. **Mandatory Safety & Overhead Gates:**
   - `0` soundness regressions (`Refuted == 0`, `Errors == 0`, `cross_arm_conflicts == 0`; 100% SAT lifted-verified, 100% UNSAT `varisat-checker`-verified).
   - Nominated selector `overhead_ms` `p95 < 25 ms`.
4. **Confirmatory Gate Verdict on Untouched `confirm`:**
   - Primary baseline benchmark: `B* = max(B0-cdcl, B0-reduced, H-cheap)` at `250 ms` and `500 ms`.
   - **PROMOTE LEARNED (`R-*`):** Nominated learned arm passes soundness + overhead, achieves **`>= +0.05`** paired gain over `B*` at `250 ms` OR `500 ms` with one-sided sign-test $p < 0.05$, beats `R-sham` ($p < 0.05$), AND materially outperforms deterministic `H-bcp` (`delta vs H-bcp >= +0.02` with $p < 0.05$).
   - **PROMOTE DETERMINISTIC `H-bcp` (CLEAN NEGATIVE FOR LEARNED WEIGHTS):** `H-bcp` passes soundness + overhead and achieves `>= +0.05` over `B*` at `250 ms` OR `500 ms`, while the nominated learned arm does **not** beat `H-bcp` — demonstrating that deterministic 1-step BCP captures the subsecond headroom without needing learned weights.
   - **CLOSE SUBSECOND REOPEN:** Neither the nominated learned arm nor `H-bcp` clears `+0.05` over `B*` at `250 ms` or `500 ms`, or soundness/overhead gates fail.
