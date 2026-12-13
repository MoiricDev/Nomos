# Study X-44-Screen Preregistered Protocol (`0 CU` Public Diagnostic Opening Screen)

## 1. Objective & Governance Binding

Per [Study X-44 Colloquium Ruling (`H3` Adoption)](file:///home/kmosoti/Projects/labs/violet/experiments/X-44/colloquium-ruling.md) (GPT-6.2 Astra Round-2 final ruling, Carbon sign-off `#145`), Leonardo `v0.3` adopts **H3** (Frozen `<= 2B` Semantic Compiler + Deterministic Internal-Language Microkernel + External Bitemporal Memory) and keeps the 256-root Study `X-44` **reserved (`waiting`)** until a pre-registered public diagnostic screen establishes genuine common residual failure across existing frozen compilers.

`X-44-Screen` is a strictly **`0 CU`** local diagnostic study executed on `fedora-blade` after `v0.3-Build` (`fe36ed21`). Its sole purpose is to measure:
1. `100%` deterministic kernel truth (`typed_obs`) across `TwoClockStore`, `PersistentLexicalIndex`, `SpecFrameDescriptor`, `SurfaceIR -> CoreCIR` lowering, `Z3Session`, and `FrameCollisionPolicy`.
2. Compiler algebraic composition (`canonical`), schema-parametric transfer (`alpha_direct` vs `alpha_bound`), raw bitemporal retrieval grounding (`raw`), and 3-draft menu recoverability (`menu3`) across all four frozen `1.5B` `Q8_0` checkpoints.
3. Shadow `F-185` two-view witness disagreement and matched-coverage error accounting on incumbent `theta0-sft1`.
4. Astra's binding **`>= 4` qualifying common residual roots in EACH disjoint 32-root panel** opening gate for Study `X-44`.

---

## 2. Custody, Implementation & Budget Constraints

- **Budget:** Strictly **`0.00 CU`** (zero Colab sessions, zero training, local `fedora-blade` inference and CPU verification only).
- **Pure-Rust Boundary:** Rust `1.100.0`, edition `2024`, `#![forbid(unsafe_code)]`, every `.rs` file strictly `<= 350` LOC verified via `cargo +1.100.0 run --locked --offline -p xtask -- verify-boundaries`, zero Python research code.
- **Protected-Split Custody:** Strictly public `Split::Train` diagnostic roots (`x44-scr-a-00..31` and `x44-scr-b-00..31`), held strictly outside fitting and tuning. Verified `0` ID overlap and `0` normalized-prose overlap against `train_v2`, `train_v3`, `dev`, and `x41_dev`. **Zero** access to sealed confirm artifacts (`prompts_confirm.json`, `prompts_x41_confirm.json`, `x41_confirm.rs`, or per-item confirm drafts).
- **Blade Resource Envelope:** Executed through `workflow/run-gpu` (`workflow/gpu_worker.py` `admit_x44_screen`), pinned to `4` physical CPU cores (`workflow/run-cpu`), under current-boot `X-00` qualification (`16 GB` host RAM, `0 B` swap, `<= 3,584 MiB` kernel `dmem` hard cap, `0 B` retained VRAM after exit).
- **Per-World Memory & Evidence Caps:** `<= 4,096 B` visible retrieved evidence packet per query and `<= 32,768 B` durable per-world state (`PersistentLexicalIndex` + `TwoClockStore`).

---

## 3. Experimental Design: `2 x 32` Disjoint Panels, 4-View Quartet & `Frame-Collision`

`export-x44-screen` deterministically constructs **64 independently authored public `Split::Train` diagnostic roots** partitioned into two disjoint 32-root non-security panels:

| Panel | Root IDs | Domain `SpecFrame` | Composition (`32` roots/panel) |
|---|---|---|---|
| **Panel A** | `x44-scr-a-00..31` | `thermal_interlock_v1` (`8` typed thermal observables) | `24` `SufficientUnique` + `2` `SufficientContradictory` + `2` `InsufficientAmbiguous` + `4` `FrameCollision` (`InsufficientUnobserved`) |
| **Panel B** | `x44-scr-b-00..31` | `clinical_dosing_v1` (`8` typed clinical observables) | `24` `SufficientUnique` + `2` `SufficientContradictory` + `2` `InsufficientAmbiguous` + `4` `FrameCollision` (`InsufficientUnobserved`) |

### 3.1 Per-Root Grounding Archetypes & Bitemporal Controls
- **24 Groundable Roots per Panel (`SufficientUnique`):** Hard Boolean/relational compositions (`XOR`, De Morgan `!(A || (B && C))`, nested preconditions, reversed-operand inequalities `const <op> var`, `"unless exempt"` exception guards), each paired with a bitemporal history containing:
  1. `1` backdated correction (`tx_2 > tx_1`, `valid_2 < valid_1`),
  2. `1` last-support withdrawal (`TwoClockStore` disjunctive support collapse),
  3. `1` untrusted/`Imagined` decoy (quarantined by authority policy), and
  4. zero-stem aliases (`raw_world` lexical challenge).
- **4 Negative/Ambiguity Controls per Panel:** `2` `SufficientContradictory` + `2` `InsufficientAmbiguous` roots requiring exact abstention (`abstain_contradiction` / `abstain_ambiguous`).
- **4 `FrameCollision` Pairs per Panel (`InsufficientUnobserved`):** Worlds with identical valuations over all declared `SpecFrame` observables whose rule depends on an undeclared observable `z` outside the frame:
  - **Epoch `e`:** Must emit `AbstainUnmodeled(z)` with zero forced wrong admissions.
  - **Epoch `e+1`:** Grounds deterministically **only** after both an authorized `FrameAmendment` adding `z` and an authorized live observation of `z` via `FrameCollisionPolicy`.

### 3.2 Pre-Adjudicated 4-View Quartet & Dual `schema_alpha` Prompt Bundles
Every root carries pre-adjudicated `sufficiency_label`, frame expressibility, and gold action prior to inference, exported into **5 strictly public single-schema JSON prompt bundles** (zero gold keys, SHA-256 pinned in `experiments/X-44/gpu.json`):

1. **`w.typed_obs` (Kernel Truth Gate — offline CPU, pre-inference):** Pre-typed `BitemporalEvent` log + reference `SurfaceIR` rule.
2. **`w.canonical_nl` (`prompts_canonical.json`, `64` cases):** Legacy 8-variable `SpecFrame` identifiers, zero synonymy, high Boolean/relational composition. Isolates algebraic compilation (`Direct-DNF` vs `SurfaceIR -> CoreCIR`).
3. **`w.schema_alpha` — Dual Evaluation (falsifies baked-in 8-variable memorization):**
   - **`alpha_direct`** (`prompts_alpha_direct_panel_a.json` [`32` cases, dynamic `thermal_interlock_v1` `cir_json_schema`] + `prompts_alpha_direct_panel_b.json` [`32` cases, dynamic `clinical_dosing_v1` `cir_json_schema`]): Model outputs `CirProposal` directly in the renamed domain variables; `score-x44-screen` bijectively maps variable names back through `SpecFrameDescriptor` before Z3+Varisat equivalence verification.
   - **`alpha_bound`** (`prompts_alpha_bound.json`, `64` cases): Deterministically bound into legacy canonical slots via `SpecFrameDescriptor::rename_bijectively` public symbol table before compilation. Comparing `alpha_direct` vs `alpha_bound` isolates lexical-slot memorization from genuine algebraic generalization.
4. **`w.raw_world` (`prompts_raw.json`, `64` cases):** Legacy 8-variable schema with the `<= 4,096 B` `PersistentLexicalIndex`-retrieved bitemporal evidence packet prepended to the rule prompt.

---

## 4. Mandatory `100%` `typed_obs` Sanity Gate (Fail-Closed Pre-Inference)

Before exporting prompts or launching any Blade GPU slot, `export-x44-screen` executes the deterministic kernel truth suite across all `64` roots and writes `sanity_receipt.json`:
- `TwoClockStore` post-correction action, historical `as_of < tau_corr` snapshot preservation, last-support collapse, and untrusted/`Imagined` decoy quarantine (`100%`).
- `PersistentLexicalIndex` durable state `<= 32,768 B` and visible query read `<= 4,096 B` on every root (`100%`).
- `SurfaceIR` reference interpreter vs `lower_to_core_cir` vs live `Z3Session` equivalence (`0` mismatches).
- `FrameCollisionPolicy` (`8/8` epoch `e` `AbstainUnmodeled`, `8/8` epoch `e+1` grounded after amendment + observation).

**Fail-Closed Rule:** If `typed_obs` sanity is `< 100%`, `export-x44-screen` aborts immediately. Any typed-reference failure redirects to the harness, frame, or action interface; zero GPU slots may run.

---

## 5. Frozen Checkpoint Matrix & Blade GPU Slot Contract

All inference runs via pure-Rust `leonardo-flywheel` (`crates/leonardo-flywheel/src/runner_x44.rs`) registered in `experiments/X-44/gpu.json` (`schema: "violet-x44-screen-rust-gpu-v1"`), using `mistralrs-v0.9.5` (`Q8_0` UQFF, `dtype = "f32"`, `paged_attn = "off"`, `kv_tokens = 2048`, `prefix_cache_n = 0`). Each slot boots its checkpoint **exactly once** and serves all 5 views (plus `menu3` where configured) without reloading:

| GPU Slot (`experiments/X-44/gpu.json`) | Frozen Checkpoint (`Q8_0` UQFF) | Server Config | Outputs Written under `/data/violet/x44-screen/<slot>/` |
|---|---|---|---|
| `x44-screen-x39-15b-full` | `x39-15b-full` (`X-39` incumbent) | `max_seqs = 3`, `prefix_cache_n = 0` | `drafts_x39-15b-full_<view>_k1.json` (all 5 views) + `menu3_x39-15b-full_{canonical,raw}.json` |
| `x44-screen-theta0-sft1` | `theta0-sft1` (`X-43` SFT incumbent) | `max_seqs = 3`, `prefix_cache_n = 0` | `drafts_theta0-sft1_<view>_k1.json` (all 5 views) + `menu3_theta0-sft1_{canonical,raw}.json` (+ offline shadow `F-185`) |
| `x44-screen-arm1-verifier-sft` | `arm1-verifier-sft` (`X-43` Arm 1) | `max_seqs = 1`, `prefix_cache_n = 0` | `drafts_arm1-verifier-sft_<view>_k1.json` (all 5 views) |
| `x44-screen-arm2-rloo` | `arm2-rloo` (`X-43` Arm 2 RLOO) | `max_seqs = 1`, `prefix_cache_n = 0` | `drafts_arm2-rloo_<view>_k1.json` (all 5 views) |

### 5.1 Decoding & Receipt Specification
- **`K=1` Greedy Constrained (`all 5 views`):** `temperature = 0.0`, `seed = 42`, `max_tokens = 180`, constrained by each view's exact `cir_json_schema` (`FrozenDraftFileOut`, `schema: "violet-x44-screen-frozen-drafts-v1"`).
- **`menu3` Concurrent 3-Draft Batch (`canonical` & `raw` for `x39-15b-full` and `theta0-sft1`):** `(T=0.0, seed=42)`, `(T=0.7, top_p=0.95, seed=101)`, `(T=0.9, top_p=0.95, seed=202)`, `max_tokens = 180`, `prefix_cache_n = 0` (proven `<= 2,352 MiB` VRAM, `0` OOMs in Study X-41), written to `menu3_<arm>_<view>.json` (`schema: "violet-x44-screen-menu3-v1"`).
- **Slot Receipt (`receipt.json`):** Records `cold_load_ms`, co-resident `peak_vram_bytes` (must satisfy `<= 3,584 MiB`), `peak_ram_bytes`, `final_vram_bytes` (must equal `0`), `errors`, and SHA-256 digests of every input bundle, checkpoint weight/UQFF/train receipt, engine binary, and written output JSON. Any VRAM cap or non-zero retained VRAM failure aborts fail-closed.

---

## 6. Offline Scoring, Shadow `F-185` & Binding Astra Opening Gate

After all 4 GPU slots complete and freeze outputs, `score-x44-screen` grades all frozen drafts offline on CPU using live Z3 + Varisat `Witness` verification:
1. **Exact Per-View & Per-Panel Metrics:** Separately reports `syntax_valid`, `admitted`, `wrong_admission`, `abstention`, `exact_equiv` across all 5 views (`canonical`, `alpha_direct_panel_a`, `alpha_direct_panel_b`, `alpha_bound`, `raw`), the `alpha_direct` vs `alpha_bound` transfer gap, and `menu3` union recoverability + quotient selector accuracy.
2. **Shadow `F-185` on `theta0-sft1`:** Replays gate-on vs gate-off on identical frozen `theta0-sft1` proposals using two-view (`canonical` vs `alpha_bound`) witness comparison and `menu3` disagreement. Reports disagreements, replayable counterexample witnesses, wrong admissions prevented, correct answers lost, and error at matched coverage.
3. **Binding Astra Opening Gate (`OPEN_X44` vs `HOLD_X44`):**
   - A root is a **qualifying common residual** iff it has pre-adjudicated sufficient visible evidence (`SufficientUnique`), passes `100%` verified in-frame `typed_obs` correction, and is **failed by BOTH `x39-15b-full` (`K=1` and `menu3`) AND ALL X-43 checkpoints (`theta0-sft1` `K=1` + `menu3`, `arm1-verifier-sft` `K=1`, `arm2-rloo` `K=1`)**.
   - **Decision Rule:**
     - **`OPEN_X44`:** `panel_a_qualifying >= 4 && panel_b_qualifying >= 4`.
     - **`HOLD_X44`:** `panel_a_qualifying < 4 || panel_b_qualifying < 4` (Study `X-44` remains reserved; zero Colab training opened).
4. **Mandatory Pause & Report Rule:** Upon completion of `score-x44-screen`, execution **must pause and report** the complete `X-44-Screen` receipts and verdict to the study lead / user **before** launching any Colab training or spending `> 0 CU`.
