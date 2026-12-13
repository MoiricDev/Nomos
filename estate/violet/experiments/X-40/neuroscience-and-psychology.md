# Pillar IV: Neuroscience & Cognitive Psychology of Cognitive Maps, World Models (`JEPA`) & Episodic Consolidation

> **Scope & Custody Note:** Integrates foundational neuroscience and cognitive psychology literature (all DOIs and paper IDs verified online) with Violet's aggregate empirical measurements (`X-03`, `X-08`, `X-17`, `X-29`, `X-30`, `X-35`, `X-39`) without accessing any held-out `confirm` prose. Claims are explicitly tagged **`[PROVED MECHANISM / MODEL]`**, **`[OBSERVED EMPIRICAL]`**, or **`[HYPOTHESIS / TESTABLE]`**.

---

## 1. Tolman (1948) Cognitive Maps, `VTE` & `TEM` $\longleftrightarrow$ `JEPA` vs. Exact Symbolic Boundaries

### 1.1 Theoretical Bridge: From Behaviorist `S–R` Chains to Latent Predictive Maps

- **Tolman (1948, *Psychological Review* `55(4):189–208`, [doi:10.1037/h0061626](https://doi.org/10.1037/h0061626)) — *Cognitive Maps in Rats and Men*:**
  Refuted Hull/Skinner stimulus–response (`S–R`) habit chaining via three behavioral phenomena: (1) **latent learning** (unrewarded maze exploration builds an internal transition structure revealed immediately once a goal is introduced), (2) **detour and shortcut generalization** when familiar routes are blocked, contrasting flexible *"broad comprehensive cognitive maps"* against brittle *"narrow strip maps"*, and (3) **Vicarious Trial and Error (`VTE`)**, where animals pause at choice points to look back and forth before acting.
- **Redish (2016, *Nature Reviews Neuroscience*, [doi:10.1038/nrn.2015.30](https://doi.org/10.1038/nrn.2015.30)) — *Vicarious Trial and Error*:**
  Shows that behavioral `VTE` corresponds neurophysiologically to **hippocampal place-cell forward sweeps**: serial simulation of candidate future trajectories at decision points prior to overt motor commitment.
- **Whittington et al. (2020, *Cell* `183(5):1249–1263`, [doi:10.1016/j.cell.2020.10.024](https://doi.org/10.1016/j.cell.2020.10.024)) — *The Tolman–Eichenbaum Machine (`TEM`)*:**
  Demonstrates how the hippocampal formation factorizes abstract, environment-invariant **relational transition structure** (medial entorhinal cortex `mEC` grid/border/band basis) from **episode-specific sensory observations** bound conjunctively in hippocampus (`CA3/CA1`), enabling zero-shot structural generalization across non-spatial relational tasks.
- **LeCun (2022, [OpenReview `BZ5a1r-kVsf`](https://openreview.net/forum?id=BZ5a1r-kVsf)) & `JEPA` Family ([`I-JEPA` `arXiv:2301.08243`](https://arxiv.org/abs/2301.08243); [`V-JEPA` `arXiv:2404.08471`](https://arxiv.org/abs/2404.08471); [`V-JEPA 2` `arXiv:2506.09985`](https://arxiv.org/abs/2506.09985)):**
  LeCun's configurable predictive world model directly formalizes Tolman's latent map in deep learning: rather than wasting capacity reconstructing unpredictable pixels or surface tokens (generative prediction), a **Joint-Embedding Predictive Architecture (`JEPA`)** maps observations to abstract latent states $s_x, s_y$ and predicts target embeddings $s_y$ from context $s_x$ (and action/condition $a$) inside representation space.

### 1.2 What Violet Already Measured (`[OBSERVED EMPIRICAL]`): Why Continuous `JEPA` Cannot Replace Symbolic `Z3`

Before adopting continuous latent predictors everywhere, `Study X-40` accounts for Violet's own three controlled empirical tests of latent / `JEPA`-style world models:

| Study & Artifact | Measured Contrast | Empirical Result on Violet Tasks | Epistemic Lesson for `Leonardo v0.2` |
| --- | --- | --- | --- |
| **`X-03`** ([`verification.md`](file:///home/kmosoti/Projects/labs/violet/experiments/model-comparisons/runs/capacity-matched-heldout-v1/verification.md)) | Latent transition-world planner (`stop-gradient` predictive latent objective, `5` paired seeds) vs. exact lookup-table control (`697` held cases) | Latent planner trailed lookup-table by **`-13.05 pp`** (`95% CI [-14.84, -11.26]`); matched dense forward MACs (`0.53%`). *(Matches `F-05`: one-step latent prediction accuracy can coexist with flat or worse multi-step goal planning.)* | Continuous latent predictors suffer multi-step planning drift on finite exact transition worlds where tabular/symbolic rollout is exact. |
| **`X-17`** ([`experiments/X-17/traces/result.md`](file:///home/kmosoti/Projects/labs/violet/experiments/X-17/traces/result.md)) | `JEPA`-style paired Rust program + execution-trace embedding vs. surface token overlap & `16` exact execution probes (`N = 192` held guard-slope near misses, `3` seeds) | Paired latent embedding & trace reconstruction BOTH scored **`0/192` (`0%`)** in every seed (participation rank `1.87–1.99 < 2.0`, matching surface token overlap); `16` exact execution probes scored **`103` exact + `89` clean abstentions (`0` wrong)** and the `81`-input oracle hit **`192/192`**. | Continuous representation similarity collapses discrete boundary distinctions (`<` vs `<=`, affine guard slopes); formal equivalence **must** live in exact `(Q_+, Q_-)` SMT verification (`Z3`). |
| **`X-30`** ([`experiments/X-30/pusht/results.md`](file:///home/kmosoti/Projects/labs/violet/experiments/X-30/pusht/results.md)) | Frozen action-conditioned `LeWM` visual rollout vs. matched pixel geometry & exact 4-branch simulator (`32` held PushT starts, `160` views) | `LeWM` trailed pixel geometry across all 5 views: native mean IoU **`0.25726` vs `0.32083`** (`-0.06357`, `95% CI [-0.10711, -0.02335]`); palette/draw-order changes at `1.000` silhouette IoU flipped `8/32` SVG choices (`0` for geometry); exact simulator search hit `0.33597` (`76.3 ms` p95). Closed in `V-D-LEWM-PAIR-READOUT`. | Smooth pixel-embedding rollouts remain fragile under nuisance visual shifts and cannot outrank exact symbolic/geometric models when state/simulator access exists. |

**Synthesis (`TEM` Division of Labor + `VTE` Mapping):**
1. **Separate `mEC` Structural Map (`SpecFrame` + `Z3`) from Sensory `LoweringBinding` (`JEPA` Deferred):** In `TEM` terms, `SpecFrame` (`crates/leonardo-core`) and `Z3` play the role of an exact relational structural basis (`X-39` achieved `16/16` boundary and `16/16` conditional confirm accuracy). Continuous `JEPA` predictors fail when pressed to replace discrete symbolic boundary equivalence (`X-17` `0/192`), *while* their proper prospective role is **deferred perceptual `LoweringBinding`** (`X-29 H1`'s `0/32` native `ConceptARC` and `4/16` raw `CoGenT` vs `16/16` privileged CoGenT gap, and [`X-32`](file:///home/kmosoti/Projects/labs/violet/experiments/X-32/video/claim-boundary-result.md)'s ungrounded video extraction gap).
2. **`VTE` $\longleftrightarrow$ `X-41` Multi-Draft Counterfactual Rollout (`[HYPOTHESIS / TESTABLE]`):** Just as hippocampal `VTE` evaluates multiple candidate futures at choice points before commitment (`Redish 2016`), **`X-41`** keeps frozen `x39-15b-full-k1` and evaluates a **`3`-draft menu** via exact `(Q_+, Q_-)` equivalence quotienting and deterministic separating-witness comparison prior to execution commitment. (`Coconut` continuous latent lookahead stays deferred unless `X-41` and `X-43` leave irreducible single-pass commitment residuals.)

---

## 2. Johnson-Laird Mental Models & Counterexamples $\longleftrightarrow$ `(Q_+, Q_-)` Witness Discovery

- **Johnson-Laird (2001, *Trends in Cognitive Sciences*, [doi:10.1016/S1364-6613(00)01751-4](https://doi.org/10.1016/S1364-6613(00)01751-4); 2010, *PNAS*, [doi:10.1073/pnas.1012933107](https://doi.org/10.1073/pnas.1012933107)) & Johnson-Laird & Hasson (2003, *Memory & Cognition*, [doi:10.3758/BF03196130](https://doi.org/10.3758/BF03196130)):**
  - **The Principle of Truth:** Under bounded working memory, biological reasoners represent *what is true* in a default mental model and omit explicit falsity models unless forced to flesh out alternatives. That predicts systematic human illusions specifically on **negated disjunctions** (`¬(A ∨ B)` vs `(¬A ∨ B)`).
  - **Violet Correspondence (`[OBSERVED EMPIRICAL]` + `[HYPOTHESIS]`):** This cognitive signature mirrors `X-39`'s remaining error cluster: `x39-15b-full-k1` achieved `16/16` on boundary and conditional strata yet stumbled (`4/12` `Incomparable`) on `equivalent_rewrite` templates such as `train_v2.rs:238` (`"Never block ... unless either A or B"`).
  - **Counterexamples as Refutation:** In Johnson-Laird & Hasson (2003), human deductors overturn invalid inferences precisely by constructing a concrete **counterexample model** satisfying premises while violating conclusions—providing the direct cognitive-science counterpart to `SpecFrame` Non-Vacuity (`+25.00 pp`, `p = 1.53e-5` in [`X-35`](file:///home/kmosoti/Projects/labs/violet/experiments/X-35/result.md)) and concrete $(Q_+, Q_-)$ separating witnesses $u^*$.

---

## 3. Dual-Process Reasoning & Conflict Monitoring $\longleftrightarrow$ `X-41` Disagreement Routing

- **Evans & Stanovich (2013, *Perspectives on Psychological Science*, [doi:10.1177/1745691612460685](https://doi.org/10.1177/1745691612460685)):**
  Distinguishes autonomous **Type 1** associative processing (fast, cached policy readout—here greedy `K=1` LoRA decoding) from working-memory-bound **Type 2** cognitive decoupling (hypothetical simulation over explicit alternatives).
- **Botvinick, Braver, Barch, Carter & Cohen (2001, *Psychological Review*, [doi:10.1037/0033-295X.108.3.624](https://doi.org/10.1037/0033-295X.108.3.624)):**
  Formalizes anterior cingulate cortex (`dACC`) **conflict monitoring** as detecting co-activated incompatible candidate responses (`energy` / disagreement across representations) and dynamically recruiting controlled cognitive adjustment.
- **Direct Design Mapping (`[HYPOTHESIS / TESTABLE]`):**
  In **`X-41`**, `Z3` equivalence quotienting over `M = 3` diverse drafts acts as an exact formal `dACC` conflict monitor:
  - When all surviving candidates agree (`q = 1`), Type 1 fast execution runs with minimal overhead.
  - When distinct equivalence classes conflict (`q >= 2`), symbolic conflict triggers deterministic AST back-translation and counterfactual witness inspection (and separates any 1-query **Dialogic Witness** recovery cleanly under a branch-frozen protocol).
  - **Shared Cognitive Pitfall — Fluent Correlated Error (`[OBSERVED CONSEQUENCE]`):** Human `dACC` and neural consensus fail identically when a biased intuitive heuristic yields *unanimous wrong agreement* with low response conflict ("reasoning illusions"). Hence `X-41` must report wrong `q = 1` consensus rate separately rather than assuming consensus implies correctness.

---

## 4. Episodic Mental Time Travel & Complementary Learning Systems (`CLS`) $\longleftrightarrow$ `X-42` & `X-43`

- **Tulving (2002, *Annual Review of Psychology*, [doi:10.1146/annurev.psych.53.100901.135114](https://doi.org/10.1146/annurev.psych.53.100901.135114)):**
  Separates general **semantic knowledge** from autonoetic **episodic memory** bound to specific temporal coordinates ("mental time travel"). Answering historical vs. post-correction queries in [`X-29 H3`](file:///home/kmosoti/Projects/labs/violet/experiments/X-29/scientific-decision.md) (`LongMemEval` `1/60`, `0` grounded queries without `question_date`) requires explicit temporal binding `(I_V x I_T)` rather than timeless fact lookup.
- **McClelland, McNaughton & O'Reilly (1995, *Psychological Review*, [doi:10.1037/0033-295X.102.3.419](https://doi.org/10.1037/0033-295X.102.3.419)) & Mattar & Daw (2018, *Nature Neuroscience*, [doi:10.1038/s41593-018-0232-z](https://doi.org/10.1038/s41593-018-0232-z)):**
  - **CLS Stability–Plasticity Principle:** Fast one-shot overwriting inside distributed neocortical weights causes catastrophic interference unless separated into (1) a **fast pattern-separated episodic store** (hippocampus) and (2) **slow interleaved replay consolidation** (neocortex).
  - **Empirical Confirmation in Violet (`[OBSERVED EMPIRICAL]`):** In [`X-08`](file:///home/kmosoti/Projects/labs/violet/experiments/X-08/continual-replay/result.md), sequential training without interleaved replay lost **`98.40` percentage points** of prior-class accuracy (`23.09%` FIFO vs `78.84%` uniform replay), confirming classic CLS catastrophic interference on Violet workloads.
  - **Prioritized Replay (`Gain x Need`, Mattar & Daw 2018):** Just as hippocampal replay prioritizes high-Expected-Value-of-Backup transitions, Violet's **`X-42`** places rapid one-shot temporal updates and backdated corrections cleanly inside a **symbolic two-clock episodic ledger (`<= 32 KiB` state, zero runtime weight updates)** while **`X-39` / conditional `X-43`** reserve weight plasticity for offline Colab interleaved contrastive + `RLOO` consolidation (`<= 1 pp` legacy stratum loss).
