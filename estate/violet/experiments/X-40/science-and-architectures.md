# Pillar II: 2024–2026 Frontier Architectures (`Colab` Full-Train $\to \le 3,584\text{ MiB}$ Blade-Deploy)

---

## 1. Grammar-Constrained Decoding Distortion & Reference-Free Multi-Draft Consensus

### 1.1 Why Token-Level Grammar Masking Distorts Reasoning (`GAD` vs. `GCD`)

`[PROVED MATHEMATICAL PROPERTY + OBSERVED EMPIRICAL]`:
Standard Grammar-Constrained Decoding (`GCD`), implemented at ultra-low overhead in Rust via [`llguidance`](https://github.com/guidance-ai/llguidance) (~50 µs/token; `X-35` verified 100% mask parity across Qwen2/Qwen3 BPE and RWKV World vocabularies) and [`XGrammar` (`arXiv:2411.15100`)](https://arxiv.org/abs/2411.15100) (context-independent adaptive token mask cache yielding up to 100× speedup), enforces $x_t \in \mathrm{ValidNext}(G, x_{<t})$ by zeroing invalid logits and renormalizing locally:
$$q_{\text{GCD}}(x_t \mid x_{<t}) = \frac{p_\theta(x_t \mid x_{<t})\,\mathbf{1}[x_t \in \mathrm{ValidNext}(G, x_{<t})]}{\sum_{x' \in \mathrm{ValidNext}} p_\theta(x' \mid x_{<t})}.$$

- **Park et al. (2024, NeurIPS, [`arXiv:2405.21047`](https://arxiv.org/abs/2405.21047)) — *Grammar-Aligned Decoding (GAD)*:** Prove that $q_{\text{GCD}}$ diverges arbitrarily from the true grammar-conditioned posterior $p_\theta(x_t \mid x_{<t}, X \in \mathcal{L}(G)) \propto p_\theta(x_t \mid x_{<t}) \cdot P_\theta(X_{>t} \in \mathcal{L}(G) \mid x_{\le t})$ because local validity ignores future grammatical probability mass. Their **ASAp** algorithm constructs sound over-approximations of expected future grammaticality from sampled prefixes to sample faithfully from $p_\theta(\cdot \mid X \in \mathcal{L}(G))$.
- **Tam et al. (2024, EMNLP, [`arXiv:2408.02442`](https://arxiv.org/abs/2408.02442)) — *"Let Me Speak Freely?"*:** Empirically demonstrate that rigid schema constraints directly during reasoning degrade multi-step inference compared to free-form reasoning followed by structured extraction.
- **Direct Match to Violet Evidence ([`X-35`](file:///home/kmosoti/Projects/labs/violet/experiments/X-35/result.md), [`X-37`](file:///home/kmosoti/Projects/labs/violet/experiments/X-37/result.md), [`X-39`](file:///home/kmosoti/Projects/labs/violet/experiments/X-39/result.md)):**
  1. In `X-35` zero-shot `Qwen2.5-Coder-1.5B` on `confirm`, `free` beat `constrained` (`7W/8L`, `0.2273` vs `0.2045` `groundable_valid_coverage`).
  2. In `X-35` v1 under-specified prompts, `llguidance` forced syntax from `0.00–0.05` up to `0.89–1.00`, *yet* induced **`26` (`Qwen3-1.7B`) and `21` (`Qwen2.5-Coder-1.5B`) vacuous `P => P` tautologies**—local grammar allowed copying `rule_dnf` into `precondition` as a low-perplexity escape hatch.
  3. In `X-39`, contrastive SimPO+SFT training shifted $p_\theta$ onto valid CIR structures (`16/16` each on boundary and conditional strata), leaving **`8` `Equivalent` + `4` `Incomparable` on `equivalent_rewrite`** (`0.9375` `60/64` overall; `0` triggered repairs on `dev`, and `0/44` `confirm` Witness coverage at `500 ms`—relying on offline `X-37` repair context where `1.5B` gained only `1` groundable admission in `27` repairs).
  4. **Competing Hypotheses for the `4/12` `equivalent_rewrite` Residual (`[UNVERIFIED HYPOTHESES]`):** Note carefully that **`X-39` did NOT run a free-decoding ablation**. While schema-first JSON (`status -> precondition -> rule_dnf`) forcing early polarity commitment without lookahead is plausible, semantic parsing difficulty on the `train_v2.rs:238` template phrasing (`"Never block ... unless either A or B"`—where negated-disjunction scope inversion flips polarity) is an equally strong unseparated explanation.

### 1.2 Reference-Free Autoformalization Adequacy & Multi-Draft Routing (`X-41`)

In `X-39`, `x39-15b-full-k1` produced `4` `Incomparable` errors on `equivalent_rewrite` (`4/64` overall), and **`Direct` vs `Witness` agreed on `64/64` items (`0.9375 == 0.9375`)** because all 4 errors were syntactically valid, non-vacuous, and numerically grounded! When `gold_cir` is absent at runtime, unary non-vacuity *cannot* detect a well-typed wrong translation.

Frontier autoformalization literature establishes two orthogonal reference-free signals:
- **Poiroux et al. (2024, [`arXiv:2406.07222`](https://arxiv.org/abs/2406.07222)) — `BEq+` & `ProofNetVerif`:** Show bidirectional semantic equivalence checking must block trivial library proofs while enforcing tight premise-conclusion equivalence across `3,752` annotated pairs.
- **Li et al. (2024, NeurIPS, [`arXiv:2410.20936`](https://arxiv.org/abs/2410.20936)) — Symbolic Equivalence + Back-Translation Consistency:** Cluster $k$ sampled formalizations by automated theorem prover / SMT equivalence, then back-translate (informalize) each formal candidate to English and score semantic consistency against the input prose.

**Binding `X-41` Design & Correlated-Error / Timing Safeguards (`[HYPOTHESIS / DESIGN]`):**
Before training any new model or changing architectures, test **frozen `x39-15b-full-k1`** under a **`3`-draft menu selector** (`19`-root `dev` menu-sufficiency check requiring `14.59%` one-sided `95%` upper bound before scaling, then **`96` independent primary rewrite roots**):
1. **Diverse `3`-Draft Menu Generation (`x39-15b-full-k1`):** Generate `M = 3` candidate CIR proposals `{N_1, N_2, N_3}` (e.g., greedy `T=0`, prompt-perturbation / clause-canonicalization, and bounded sampling—without assuming unvalidated weak cross-models like `05b` or `B0` unless measured).
2. **Unary `Witness` Filter:** Discard syntax errors, vacuous `P => P`, and ungrounded numeric literals.
3. **Exact Pairwise $(Q_+, Q_-)$ Equivalence Quotient (`Z3Adapter`) + Latency Audit:** Partition surviving candidates into equivalence classes $\{C_1, \dots, C_q\}$ via $\le \binom{M}{2}$ `verify_diff` calls:
   - **Timing caveat (`z3_adapter.rs:211`):** Do **not** assume `< 15 ms` offline without measuring! [`z3_adapter.rs:211`](file:///home/kmosoti/Projects/labs/violet/crates/leonardo-lexical/src/z3_adapter.rs#L211) invokes external `z3` subprocesses; wall-clock pairwise cost must be metered end-to-end (and pooled/minimized if needed) to clear Blade's `p95 <= 2,500 ms` warm end-to-end SLA.
   - **Correlated-error caveat:** Candidates sampled from the same checkpoint/synthetic distribution (`train_v2.rs`) can agree on the **same wrong equivalence class** (`q = 1`, zero disagreement). `X-41` must therefore measure and report **both** (a) how many erroneous items produce `q >= 2` distinct valid surviving classes and (b) wrong consensus rate (`q = 1` wrong), alongside non-regression against greedy `T=0` on `X-39` rewrites and controls.
4. **Deterministic AST Back-Translation Selector + Separate Branch-Frozen Witness Metric:** Because `CIR` has only 8 observables and 6 comparators, back-translation into plain English + concrete separating witnesses $u^*_{ab} \in Q_+(C_a, C_b) \cup Q_-(C_a, C_b)$ is **100% deterministic and hallucination-free**. Score automated menu selection first, and report interactive 1-query **Dialogic Witness** recovery strictly as a separate branch-frozen measurement rather than conflating user-oracle help with autonomous translation accuracy.

---

## 2. Post-AR & Latent Compute Under `fedora-blade`'s `3,584 MiB` Roofline (Deferred Survey)

**Measured Blade Hardware Constraints (`sm_86`, `[OBSERVED EMPIRICAL]`):** `fedora-blade` (`RTX 3060 Laptop`, **`3,584 MiB` hard CUDA `dmem` cgroup cap**, `16 GB` host RAM, `0 B` swap, `0 B` retained VRAM at exit). Baseline `X-39` metered footprints: `Qwen2.5-Coder-0.5B` BF16 = `988 MB` weights / `1,272.87 MiB` peak CUDA VRAM / `407.5 ms` p95; `Qwen2.5-Coder-1.5B` `Q8_0` UQFF = `1.53 GiB` weights / `1,935.92 MiB` peak CUDA VRAM / `1,014.6 ms` p95 (`1,648.08 MiB` headroom remaining).

### 2.1 Quantization Margin Bounds (`Q8_0` vs. `Q4_K_M`)

- **Li et al. (2025, [`arXiv:2505.11574`](https://arxiv.org/abs/2505.11574) — *Quantization Meets Reasoning*; initial study [`arXiv:2501.03035`](https://arxiv.org/abs/2501.03035)) & ThinkSLM ([`arXiv:2502.11569`](https://arxiv.org/abs/2502.11569)):** Demonstrate that 4-bit PTQ (`Q4_K_M` / AWQ / GPTQ) inflicts **sharp, non-uniform degradation on small ($\le 3\text{B}$) reasoning models**, because early-token rounding noise flips discrete symbolic operators (`<` vs `<=`, sign inversions) and cascades irreversibly.
- **Weight-Memory Arithmetic (`[CALCULATION — weights alone]`, assuming `34` bytes per `32` `Q8_0` weights = `1.0625 B/param`):** At `Q8_0`, `3.0B` requires $\approx 3,040\text{ MiB}$ and `3.5B` requires $\approx 3,546\text{ MiB}$ for **weights alone**, before adding CUDA context, KV cache, or runtime buffers—leaving practically zero runtime margin under `3,584 MiB`. Thus `Q8_0` practically tops out near $\le 2.2\text{B}$ parameters unless aggressive weight/KV budgeting is engineered, whereas `Q4_K_M` ($\approx 0.56\text{ B/param}$) exposes symbolic operators to 4-bit rounding noise.

### 2.2 Architecture Tradeoff Matrix & Explicit Deferral Rulings

| Architecture Family & Key 2024–2026 Anchors | Core Mechanism | Blade VRAM Arithmetic (`<= 3,584 MiB`?) | Latency / Bandwidth Check | Pure-Rust Status (`Candle`/`Burn`/`CubeCL`/`mistral.rs`) | Astra Charter Disposition |
| --- | --- | --- | --- | --- | --- |
| **(a1) Looped / Recurrent-Depth (`Huginn-3.5B`, [`arXiv:2502.05171`](https://arxiv.org/abs/2502.05171))** | Prelude + Shared Core $\times r$ loops + Coda. | `[CALCULATION]`: `3.5B` `Q8_0` weights alone $\approx 3,546\text{ MiB}$ (exceeds `3,584 MiB` once CUDA/KV added). Forces `Q4_K_M` risk. | Linear in $r$. | Moderate in `Candle` / `Burn`; no stock `mistral.rs` loop KV. | **Out-of-envelope at `Q8_0`.** |
| **(a2) Small LoopLMs (`Ouro-1.4B/2.6B`, [`arXiv:2510.25741`](https://arxiv.org/abs/2510.25741); `MELT`, [`arXiv:2605.07721`](https://arxiv.org/abs/2605.07721))** | Shared looped layers + `MELT` cross-loop KV sharing. | `[CALCULATION]`: `Ouro-1.4B` (`24` layers, `16` KV heads, `head_dim=128`) uses **`384 MiB` per `2048`-token BF16 loop cache** (`1,536 MiB` for 4 loops, `3,072 MiB` for 8 loops!) unless `MELT` KV-sharing or short $L$ is used. `Q8_0` weights $\approx 1.49\text{ GiB}$. | Unmeasured on `sm_86`. | Moderate in `Candle` / `Burn`; custom cache needed. | **DEFERRED** until `X-41` shows frozen `1.5B` rewrite saturation fails. |
| **(a3) Continuous Latent Thought (`Coconut`, [`arXiv:2412.06769`](https://arxiv.org/abs/2412.06769))** | Feeds last hidden state back as continuous embedding ($n$ steps) before JSON emission. | Fits `Qwen2.5-Coder-1.5B` `Q8_0` weight envelope (`1,935.92 MiB` observed baseline peak + tiny KV increment). | Requires changing inference loop out of `mistral.rs` `llguidance` pipeline. | Good in `Candle`; requires new training + serving loop. | **DEFERRED** until `X-41` & `X-43` isolate prompt/rewrite ceiling vs latent depth need. |
| **(b) Masked AST Diffusion (`MDLM`, [`2406.07524`](https://arxiv.org/abs/2406.07524); `LLaDA`, [`2502.09992`](https://arxiv.org/abs/2502.09992); `LLaDA-1.5`, [`2505.19223`](https://arxiv.org/abs/2505.19223); `Mercury`, [`2506.17298`](https://arxiv.org/abs/2506.17298); `DiffuCoder`, [`2506.20639`](https://arxiv.org/abs/2506.20639); `BD3-LM`, [`2503.09573`](https://arxiv.org/abs/2503.09573); `dKV-Cache`, [`2505.15781`](https://arxiv.org/abs/2505.15781); `Fast-dLLM`, [`2505.22618`](https://arxiv.org/abs/2505.22618); `CDD`, [`2503.09790`](https://arxiv.org/abs/2503.09790))** | Bidirectional masked token denoising. | `[CALCULATION]`: `1B` BF16 weights alone = **`1,907 MiB`**, **exceeding the `1,648.08 MiB` headroom** alongside `X-39` `1.5B` (`1,935.92 MiB`), so co-loading requires swapping or quantization! `7B–8B` = OOM. | `[EXTERNAL CLAIM]`: `Mercury` `1,109 tok/s` is `H100`. `[CALCULATION]`: `4` passes over `128` tokens on `1B` BF16 moves `~8 GB` weight traffic / `1.02 TFLOP` (`~80 GB/s`, `10.2 TFLOP/s` for `< 100 ms`), unmeasured on `sm_86`. Also in `X-39`, `0` repairs triggered on `dev` (`K=1` already `64/64`). | High complexity: bidirectional mask engine + new `Candle`/`Burn` serving path. | **DEFERRED** (`X-39` triggered `0` dev repairs; `X-37` gained `1/27`). Revisit only if multi-draft repair latency dominates after `X-41`. |
| **(c) `O(1)` Linear State / Memory (`RWKV-7`, [`2503.14456`](https://arxiv.org/abs/2503.14456); `Gated DeltaNet`, [`2412.06464`](https://arxiv.org/abs/2412.06464); `Titans`, [`2501.00663`](https://arxiv.org/abs/2501.00663))** | Fixed-size recurrent matrix/MLP state. | `[OBSERVED EMPIRICAL]`: `RWKV-7-1.5B Q4_K_M` metered `1,130.7 MiB` peak VRAM (`X-35`). | `[OBSERVED EMPIRICAL]`: `X-35` `371 ms` (`0.4B`) / `1,035 ms` (`1.5B`). | Requires fused Rust/CUDA kernels if customized. | **DEFERRED** in `X-42`: $O(1)$ lossy superposition loses valid/transaction time & provenance; must test structured two-clock ledger first. |

### 2.3 Pure-Rust Inference & Kernel Ecosystem Boundaries

- **[`Candle`](https://github.com/huggingface/candle) (`0.11.1`):** Proven in `X-37` & `X-39` (`FrozenMatmul`, `SoftmaxAnalyticBwd`, `Var::set` AdamW) under `#![forbid(unsafe_code)]`; candidate substrate for conditional `X-43` RLOO training on Colab.
- **[`Burn`](https://github.com/tracel-ai/burn) + [`CubeCL`](https://github.com/tracel-ai/cubecl):** Pure-Rust JIT kernel compiler (CUDA/WGPU/ROCm) — **explicitly deferred** (`X-00` qualification on `dmem` & `0 B` exit parity required before any non-Candle runtime experiment).
- **[`mistral.rs`](https://github.com/EricLBuehler/mistral.rs):** Active `X-39` Blade serving runtime (`Q8_0` UQFF + `llguidance`, `paged_attn = "off"` to respect `3,584 MiB` `dmem` cap), reused directly for `X-41` (`x39-15b-full-k1`).

---

## 3. Online Verifier-RL (`RLVR`) & Solver-Guided Distillation on Colab (`A100`/`H100`)

### 3.1 Frontier RLVR & Formal-Verification Literature Synthesis

- **Outcome-Driven RLVR:** [`DeepSeek-R1` (`arXiv:2501.12948`)](https://arxiv.org/abs/2501.12948) established critic-free **GRPO** over verifiable math/code execution rewards; [`RLOO` (`arXiv:2402.14740`)](https://arxiv.org/abs/2402.14740) established unbiased leave-one-out REINFORCE variance reduction ($A_i = r_i - \frac{1}{G-1}\sum_{j\neq i} r_j$) with zero value-head memory.
- **Formal Theorem Proving & Rust Verification RL:**
  - [`DeepSeek-Prover-V2` (`arXiv:2504.21801`)](https://arxiv.org/abs/2504.21801): Recursive `have`-subgoal decomposition + GRPO on binary Lean 4 verification rewards + structural consistency reward.
  - [`Kimina-Prover` (`arXiv:2504.11354`)](https://arxiv.org/abs/2504.11354): Reasoning-pattern RLVR flattening search trajectories into single-pass CoT reasoning, **distilled down to `1.5B` and `7B` edge provers**.
  - [`Lean-STaR` (`arXiv:2407.10040`)](https://arxiv.org/abs/2407.10040): Interleaving latent/NL thoughts with formal proof tactics via expert iteration.
  - **Deferred Rust Verification Horizon:** [`Verus` (`arXiv:2303.05491` / `10.1145/3586037`)](https://arxiv.org/abs/2303.05491), [`AutoVerus` (`arXiv:2409.13082`)](https://arxiv.org/abs/2409.13082) (`VEval` diagnostic-classified repair loops for Rust SMT ghost proofs), and [`Kani` (`arXiv:2607.01504`)](https://arxiv.org/abs/2607.01504) (MIR-to-CBMC Rust model checking with function/loop contracts) provide future literature context, **explicitly deferred** while `Leonardo` operates on finite bounded `CIR` schemas.

### 3.2 Online RLOO Baseline vs. Naive Shaped-Lattice Reward Pitfalls (Conditional `X-43`)

Offline SimPO (`X-39`) trains only on pre-synthesized negatives; **online RLVR** (conditioned on reproducible grounded `1.5B` errors persisting after `X-41`) scores the model's *own* on-policy rollouts $\{y^{(1)}, \dots, y^{(G)}\}$ directly against authoritative **`Z3`** semantic equivalence on `Split::Train`.

**Critical Counterexample to Naive Shaped $(Q_+, Q_-)$ Rewards (`GPT-6.2 Astra` Refutation — `[PROVED ARITHMETIC]`):**
An earlier draft proposed `-0.25` for `StrictRefinement` (`UNSAT, SAT`), `-0.75` for `StrictRelaxation`, `-0.80` for vacuity/ungrounded literals, and `-0.90` for `Incomparable`, while omitting `UNK`/timeout, malformed-on-control, and non-canonical-abstention outcomes. That table fails on two counts:
1. **Conjunction Gaming Over True Rules:** Suppose posterior belief places uniform `1/3` mass over three mutually incomparable rules $A, B, C$. Emitting the over-restrictive conjunction $A \land B \land C$ triggers `StrictRefinement` in all 3 cases (expected reward **`-0.25`**), whereas emitting one true atom $A$ gets `+1.0` with probability `1/3` and `Incomparable` (`-0.90`) with probability `2/3`, yielding $\frac{1 - 0.90 - 0.90}{3} = \mathbf{-0.2667}$! Thus `-0.25 > -0.2667` systematically rewards vacuous over-conjunction over calibrated guessing.
2. **Inversion & Missing Dispositions:** Scoring vacuous/ungrounded at `-0.80` above valid `Incomparable` (`-0.90`) rewards vacuity over genuine partial-symmetry errors, and omitting `UNK`/timeout (`<= 0`, never counted as control pass!) invites timeout gaming.

**Binding `X-43` Baseline Design (`[HYPOTHESIS / DESIGN]`):**
- **Baseline Reward (`exact + canonical control`):** First evaluate pure binary/exact terminal reward (`+1.0` exact `Equivalent` or exact canonical control abstention; explicit negative penalties separating `malformed`, `noncanonical_abstention`, `wrong_admission`, and `UNK/timeout`, with `StrictRefinement` shaping tested only as an ablated secondary comparator if baseline stalls).
- **Separate Error Accounting:** Always report `timeout`, `malformed`, `wrong_admission`, and `abstention` counts separately rather than folding them into one pass/fail rate.
- **Unbiased RLOO Advantage:** Use leave-one-out variance reduction $A_i = R_i - \frac{1}{G-1}\sum_{j\neq i} R_j$ (avoiding GRPO's zero-variance std division on solved groups).

### 3.3 Teacher-to-Edge Distillation & `X-08` Continual Replay Guarantees

**Observed Continual-Learning Failure Modes:**
1. **[`X-08`](file:///home/kmosoti/Projects/labs/violet/experiments/X-08/continual-replay/result.md):** Sequential learning without replay suffered `98.40` pts forgetting; uniform random replay (400 samples) recovered older classes to `78.84%` (`16.40` pts drop, `75.3%` of errors caused by logit bias toward newer over-represented classes—recoverable to `88.54%` via log-frequency logit adjustment ([Menon et al. 2021, `arXiv:2007.07314`](https://arxiv.org/abs/2007.07314)), at a cost to new-class accuracy).
2. **2026 Continual RLVR Theory:**
   - [`RL Forgets! / CPO` (`arXiv:2607.04364`)](https://arxiv.org/abs/2607.04364) proves that standard RL KL regularization evaluated *only on current-task prompts* suffers an **objective mismatch**: forgetting is driven by policy drift on *prior-task distributions*, requiring prior-task behavioral KL control (or Fisher parameter-movement surrogates).
   - [`Beyond Forgetting / CPR` (`arXiv:2608.18574`)](https://arxiv.org/abs/2608.18574) demonstrates that **Continual Prompt Replay (CPR)**—replaying prior-task prompts and sampling *on-policy* rollouts from the evolving policy—both suppresses forgetting and unlocks cross-task *shared reasoning*.

**Binding Guardrails for `X-43` Controls & Teacher Escalation (`[HYPOTHESIS / DESIGN]`):**
1. **Direct `1.5B` Control Before `7B` Teacher Escalation:** Do **not** escalate to `7B` teacher training unless `Split::Train` proves genuine teacher oracle headroom beyond direct `1.5B` RLOO (`X-43` compares `1.5B` `RLOO` against a **matched-budget refreshed SFT + contrastive control**; `no-replay` is **not** a standalone falsifier since forgetting without replay is already established).
2. **Tokenizer Compatibility Guard (`GKD`):** Tokenwise $D_{\mathrm{JSD}}(\pi_{\text{teacher}}(\cdot|x,y_{<t}) \| \pi_{\theta_S}(\cdot|x,y_{<t}))$ ([`GKD`, `arXiv:2306.13649`](https://arxiv.org/abs/2306.13649)) requires identical tokenizers/vocabularies; if teacher and student tokenizers ever differ, distillation must operate over **complete outputs or typed semantic action distributions**, never misaligned next-token logits.
3. **Small-$N$ Statistical Realism:** Passing `0/10` control failures leaves a **`25.9%` one-sided `95%` upper bound** ($1 - 0.05^{1/10}$), and enforcing a `<= 1.0 pp` non-regression gate on a `16`-item legacy stratum (`1/16 = 6.25 pp`) effectively demands **`0` net losses** before `Q8_0` UQFF packaging and sealed `confirm` scoring.
