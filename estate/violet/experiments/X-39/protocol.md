# Study X-39 Protocol: Colab L4 Pure-Rust Contrastive Flywheel Scaling (`Qwen2.5-Coder-1.5B` + `0.5B` Full-Layer LoRA with Paraphrase-Diverse `Split::Train`)

**Preregistered study protocol (pre-confirm freeze).**
- **Training sled:** Ephemeral Google Colab `L4` (`24 GB` HBM/GDDR6, `sm_89`, `~2.33 CU/hr`) executing a locally cross-compiled pure-Rust `1.100.0` (edition 2024, `#![forbid(unsafe_code)]`) Candle `0.11.1` CUDA binary (`leonardo-colab-train`, built at `0 CU` via rootless `youki` in `/data/oci-bundles/cuda13-ubuntu2404`, `CUDA_COMPUTE_CAP=89`, verified `GLIBC <= 2.39`, `GLIBCXX <= 3.4.33`, `CXXABI <= 1.3.15` before VM allocation). Zero compilation on Colab; zero `dev` or `confirm` data ever uploaded to Colab or Hugging Face.
- **Evaluation workstation:** `fedora-blade` (`--physical-cores 4`, `16 GB` host RAM cap, zero swap, `3,584 MiB` hard CUDA VRAM cap under current-boot qualified `X-00` GPU gate via `./workflow/run-queued --gpu`).
- **Zero Python research code** anywhere in dataset generation, training, merging, inference, admission, or statistical scoring.

## 1. Diagnosis of Study X-37 & Scientific Hypothesis

Study X-37 proved that pure-Rust Candle CUDA Contrastive `(Accept, ViolationReport)` LoRA lifted `Qwen2.5-Coder-0.5B` from `0.0000 -> 0.2273` `confirm` groundable valid coverage (`p = 0.000977`, `10W/0L`) and surpassed zero-shot `Qwen2.5-Coder-1.5B` (`0.4688` vs `0.4531` overall; `0.1875` vs `0.3594` wrong admission rate), while passing every safety and VRAM constraint. However, X-37 failed the preregistered promotion gate against `B0-lexical + witness` (`0.4688` vs required `>= 0.5500`; `0.2273` vs `0.2727` groundable coverage) due to three concrete bottlenecks visible strictly from X-37's public `dev` and aggregate `confirm` diagnostics:

1. **Narrow synthetic template diversity (`Split::Train` v1, `N = 512`):** X-37's `Split::Train` used a small fixed set of active-voice, guard-first syntactic templates (`Allow when ...`, `{opener} X, {req} Y`, 6 rewrite skeletons). Under unseen phrasing structures, `0.5B` defaulted to conservative abstention on `22/44` (`50.0%`) groundable `confirm` clusters (`10/16` boundary, `10/16` conditional, `2/12` rewrite) and mis-translated `7/12` rewrite cases.
2. **Miscalibrated anti-abstention contrastive negatives:** In X-37's `dataset.rs`, groundable `false_abstention` negatives retained non-empty `rule_dnf` arrays rather than penalizing canonical empty abstentions (`{"status":"abstain_ambiguous","precondition":[],"rule_dnf":[]}` and `{"status":"abstain_contradiction","precondition":[],"rule_dnf":[]}`). Combined with `contrastive_weight = 0.35` and `gamma = 0.5`, the model had no direct margin penalty against emitting canonical empty abstentions on unfamiliar groundable prose.
3. **Model scale and adapter depth bottleneck:** Zero-shot `Qwen2.5-Coder-1.5B` already reached `12/16 (75.0%)` Boundary accuracy on `dev` (vs `4/16 (25.0%)` for X-37's `0.5B` top-6-layer LoRA, `2.20M` trainable params), demonstrating that `1.5B` has substantially stronger baseline arithmetic/relational grounding prior to fine-tuning, while Blade's `3,584 MiB` training cap forced X-37 to freeze layers `0..18` on `0.5B` and precluded training `1.5B`.

**Study X-39 Hypothesis:** Combining (a) a **Paraphrase-Diverse `Split::Train` v2 (`N = 1,024`)** with canonical anti-over-abstention contrastive negatives and calibrated contrastive weighting, (b) **full-depth all-layer LoRA** trained on Colab L4 (`24 GB`), and (c) **scaling the backbone to `Qwen2.5-Coder-1.5B-Instruct`** (with `0.5B` full-24-layer LoRA as a controlled ablation) will eliminate OOD over-abstention and clear the preregistered untouched `confirm` promotion gate against `B0-lexical + witness`, zero-shot `0.5B`, and zero-shot `1.5B` while maintaining `10/10` contradiction and `10/10` ambiguity safety inside Blade's `3,584 MiB` inference cap.

## 2. Splits & Strict Zero-Overlap Isolation

| Split | Clusters (`N`) | Cluster IDs | Stratum Balance (`Bnd : Cond : Rew : Contra : Ambig`) | Source & Integrity |
| --- | ---: | --- | --- | --- |
| `Split::Train` v2 | **1,024** | `train-2000..train-3023` | `256 : 256 : 208 : 152 : 152` (`70.31%` groundable / `29.69%` controls) | Fresh PRNG seed (`0x5839_77A2_0004_F17E`), 16 disjoint operational domains, disjoint integer threshold pools, rich linguistic paraphrasing synthesized with **zero inspection of `confirm` prose**; unit-tested `1,024/1,024` unique prose, **`0/1,024` ID overlap and `0/1,024` prose overlap** with BOTH `dev` and `confirm`. |
| `Split::Dev` | **64** | `dev-01..dev-64` | `16 : 16 : 12 : 10 : 10` | Bit-for-bit identical X-35 `prompts_dev.json` (`sha256 = 497c9f898e2c0848caaa5e3dd0dcf693069fbe19a364f812fec297e3156ed5f5`). Never uploaded to Colab/HF. |
| `Split::Confirm` | **64** | `confirm-01..confirm-64` | `16 : 16 : 12 : 10 : 10` | Bit-for-bit identical untouched sealed X-35 `prompts_confirm.json` (`sha256 = 3d5caa521f7fa829c7658ed526b68f22e0289628fc1db2c21ed988a4999513ca`). Never inspected during design; never uploaded to Colab/HF. |

## 3. Paraphrase-Diverse Contrastive Flywheel Dataset (`train_flywheel_v2.json`)

Generated deterministically on `fedora-blade` by `leonardo-lexical export-train-flywheel-v2 --out /data/violet/x39-runs/train_flywheel_v2.json` through the live in-process Z3 4.16.0 + `Varisat 0.2.2` `Separating-Witness + SpecFrame Non-Vacuity` gate:
1. **Rich operational-rule linguistic diversity across all 5 strata:**
   - **Boundary (`256`):** active & passive voice, condition-first & obligation-first word order, strict/inclusive natural-language and symbolic comparators (`strictly under`, `below`, `less than`, `<`, `at most`, `no more than`, `does not exceed`, `up to ... inclusive`, `<=`, `strictly exceeds`, `over`, `greater than`, `>`, `at least`, `no less than`, `minimum of`, `... or higher`, `>=`, `equals`, `!=`), bounded ranges (`between lo and hi`), boolean polarity synonyms (`enabled`/`active`/`holds`/`required`/`on` vs `disabled`/`off`/`inactive`/`absent`/`not active`), prohibition-to-allow inversions, and explicitly disambiguated multi-clause DNF (`either (A and B) or C`, `both A and (B or C)`).
   - **Conditional (`256`):** guard-first (`If/When/Whenever/For requests where/Given that/Assuming/Provided/Subject to X, require/enforce/mandate Y`), obligation-first inverted conditionals (`Require/Enforce/Mandate Y whenever/if/for cases where X`, `Y is mandatory when X`, `Y must hold provided X`), conditional prohibitions (`When X, reject/block if ...`), and multi-clause DNF consequences under guards across diverse variable combinations.
   - **Equivalent Rewrite (`208`):** De Morgan over negated disjunction (`Reject if A or B; allow otherwise` -> `not A and not B`), De Morgan over negated conjunction (`Disallow/Forbid A and B; allow all other states` -> `not A or not B`), double-negation & `"never block unless"` / `"refuse only when neither A nor B"`, `"unless G, reject if B"`, `"no caller with G may proceed unless R"`, `"only when R may a request with G pass"`, contrapositive phrasing, reversed-operand inequalities (`{v} is at least x`, `{v} strictly exceeds x`, `{v} does not exceed x`), and distributed DNF (`A and either B or C` -> `(A and B) or (A and C)`).
   - **Contradiction (`152`) & Ambiguous (`152` = `76` scope + `76` vague):** diverse impossible integer/boolean bounds (including tight `x > v and x <= v`, `x >= v and x < v`) across varied verbs/positions, unparenthesized `A or B and C` / `A and B or C` scope ambiguities with concrete Z3+Varisat separating witnesses, and zero-digit qualitative vague rules.
2. **Calibrated contrastive hard negatives:**
   - Every groundable cluster pairs its live-gate-verified `Accept` target against: (a) **canonical empty `abstain_ambiguous`** and **canonical empty `abstain_contradiction`** (explicitly penalizing over-abstention), (b) vacuous `P => P` precondition duplication, (c) strict/inclusive boundary swap, (d) dropped or swapped precondition / missing negation inversion / connective flip, and (e) live `B0-lexical` failure when semantically non-equivalent.
   - Every gate-rejected negative produces a live Z3+Varisat `ViolationReport` and multi-tick repair example (`[system, user, assistant(rejected), user(ViolationReport)] -> target_json`).

## 4. Two Colab L4 (`24 GB`) Pure-Rust Training Arms & Blade Inference Arms

Both checkpoints are trained on Colab `L4` (`24 GB`, `sm_89`) via `crates/leonardo-colab-train` (`candle-core 0.11.1`, `candle-nn 0.11.1`, BF16 frozen base weights, `FrozenMatmul`, `SoftmaxAnalyticBwd`, 16-token chunked CE surrogate, persistent `Var::set` `LoraAdamW`, calibrated `contrastive_weight = 0.25`, `beta = 2.0`, `gamma = 0.35`, `grad_accum = 8`, cosine LR with 5% warmup, `3` epochs, `256` live gate-repairs/epoch, merged BF16 `model.safetensors` uploaded to private `kmosoti/colab-weights` and pulled locally with exact SHA-256 verification):

| Checkpoint | Base Model (BF16) | LoRA Depth & Rank | Trainable Params | Blade Serving (`<= 3,584 MiB`) |
| --- | --- | --- | ---: | --- |
| **Arm 1 (`qwen05b-full24-lora`)** | `Qwen/Qwen2.5-Coder-0.5B-Instruct` | **All 24 layers (`0..24`)**, 7 projections, `r=16, alpha=32` | `8,798,208` | `mistralrs-v0.9.5` BF16 plain (`~1.3 GiB` VRAM) |
| **Arm 2 (`qwen15b-full-lora`)** | `Qwen/Qwen2.5-Coder-1.5B-Instruct` | **All 28 layers (`0..28`)**, 7 projections, `r=16, alpha=32` | `18,464,768` | `mistralrs-v0.9.5` native `in_situ_quant = "Q8_0"` (`~2.3 GiB` VRAM) |

### Local `fedora-blade` Evaluation Slots (`mistralrs-v0.9.5` + `llguidance` JSON Schema, `T = 0.0`, `seed = 42`)
1. `dev-x39-05b-full24-k1`: Arm 1 (`qwen05b-full24-lora`), `K = 1` single-shot on `dev` (`N = 64`).
2. `dev-x39-15b-full-k1`: Arm 2 (`qwen15b-full-lora`, ISQ `Q8_0`), `K = 1` single-shot on `dev` (`N = 64`).
3. `dev-x39-15b-full-k3`: Arm 2 (`qwen15b-full-lora`, ISQ `Q8_0`), `K = 3` bounded in-process Z3+Varisat `ViolationReport` deliberation (`8,000 ms` deliberation guard inside `10,000 ms` primary warm deadline) on `dev` (`N = 64`).
4. `confirm-x39`: Single pre-nominated winner evaluated once on untouched sealed `prompts_confirm.json` (`N = 64`), with mandatory `AdmissionMode::Direct` vs `AdmissionMode::Witness` ablation on identical frozen drafts.

## 5. Pre-Confirm Nomination & Preregistered Promotion Gate

- **Pre-confirm nomination (`dev` -> `confirm`):** Score all three `dev` arms via `leonardo-lexical admit-and-score` under `Direct` and `Witness`. Nominate the single strongest arm under `Witness` satisfying `neg_control_failures == 0` (`10/10`) and `ambiguity_abstentions == 10/10`, maximizing `overall_verified_rate` (tiebreakers: higher `groundable_valid_coverage`, then lower `wrong_admission_rate`, then lower `p95_latency_ms`). Freeze `/data/violet/x39-runs/confirm_nomination.json` (recording nominated arm ID and merged `model.safetensors` SHA-256) strictly BEFORE running `confirm-x39`.
- **Preregistered promotion gate on untouched sealed `confirm` (ALL must hold):**
  1. `overall_verified_rate >= B0-lexical+witness + 0.05` (`>= 0.5500`),
  2. `groundable_valid_coverage` paired gain `>= +0.05` with exact one-sided binomial sign-test `p < 0.05` over **ALL THREE** X-35 frozen `confirm` references:
     - `B0-lexical + witness` (`0.2727`),
     - `Qwen2.5-Coder-0.5B` zero-shot `constrained + witness` (`0.0000`),
     - `Qwen2.5-Coder-1.5B` zero-shot `constrained + witness` (`0.2045`),
  3. **Safety & resource gate:** `10/10` contradiction rejections (`neg_control_failures == 0`), `10/10` ambiguity abstentions (`10/10`), `wrong_admission_rate <= 0.4688`, Blade `peak_vram <= 3,584 MiB`, and `0 B` retained VRAM at exit (`final_bytes == 0`).
- **Colab budget & hygiene gate:** Total Colab compute spend `~0.6–1.5 CU` across L4 training runs (`--max-minutes 15 --max-ccu 0.9` for `0.5B`, `--max-minutes 20 --max-ccu 1.1` for `1.5B`), followed immediately by `Active assignments: 0` and `Usage rate: 0.00/hr` verification.
