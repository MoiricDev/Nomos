# Study X-41 Protocol — Frozen `x39-15b-full-k1` + 3-Draft Equivalence-Quotient Menu Selector

- **Status:** Preregistered Phase 1 (`0 CU` Colab; strictly Blade GPU verification only)
- **Authority:** [Study X-40 Decision Charter](../X-40/decision-charter.md) · [Astra PI Review](../X-40/astra-review.md)
- **Hardware Envelope:** `fedora-blade` (`RTX 3060 Laptop 6 GiB`, kernel `dmem` cap **`3,584 MiB`**, `16 GB` RAM, `0 B` swap, **`0 B` retained VRAM** on exit)

## 1. Pinned Artifacts & Cryptographic Digests

| Artifact | Path | SHA-256 |
| --- | --- | --- |
| `leonardo-lexical` release binary | `/data/violet/x41-runs/bin/leonardo-lexical` | `cf27abd27b852ea638d420bf5538b15bcd1079f72b00a30bab00e29ad938a9a5` |
| `leonardo-flywheel` release binary | `/data/violet/x41-runs/bin/leonardo-flywheel` | `42e7e36cfd1cf4e70c41e1792396956e88859527c3c49f3cddfa323800f4b086` |
| Inference Engine | `/home/kmosoti/Projects/local-inference/artifacts/engines/mistralrs-v0.9.5/mistralrs` | `9452703109416f422c1bf99bf7ae3d51200445f868801ec8c5b59e5cadd34172` |
| Frozen Model Weights | `/data/violet/x39-runs/models/violet/x39/qwen15b-full-merged/model.safetensors` | `0b9dd25710f01ffb0468a9537b641e4b54cee5d05de2d8d9608f51cc698e976c` |
| Frozen `Q8_0` UQFF | `/data/violet/x39-runs/models/violet/x39/qwen15b-full-uqff-q8_0/q8_0-0.uqff` | `69a96a2a26611020e2facf2f72bb73ed6daa6cb6b1603187933732cbceda627a` |
| `X41Dev` public prompts (`N = 31`) | `/data/violet/x41-runs/prompts_x41_dev.json` | `7d6839404c6f151d127572375716222cd8526aba13e60904a7c49414eff4515a` |
| `X41Confirm` holdout (`N = 120`, sealed) | `/data/violet/x41-runs/prompts_x41_confirm.json` | `9872501c1d1f41cb32b0ec81c34c78fc42e6feccdc80bcd87334368a127ad00e` |
| Legacy `Dev` public prompts (`N = 64`) | `/data/violet/x35-runs/prompts_dev.json` | `497c9f898e2c0848caaa5e3dd0dcf693069fbe19a364f812fec297e3156ed5f5` |

## 2. Server Runtime Configuration

- Served via `mistralrs` `from_uqff` with `[paged_attn] mode = "off"`, `dtype = "f32"`, `device_layers = ["0:28"]`.
- Initial preregistered batching parameters (`gpu.json`): `max_seqs = 4`, `prefix_cache_n = 16`, `kv_tokens = 2048`.
- **Fallback tuning applied after Attempt 1 (`2026-11-25`):** Under `max_seqs = 4, prefix_cache_n = 16`, `x41-smoke` passed (`3,151.92 MiB`), but full `x41-dev` (`N = 31`) accumulated prefix buffers up to `3,743,329,760 B` (`3,569.92 MiB` / `3,584 MiB` cap) and suffered transient `CUDA_ERROR_OUT_OF_MEMORY` HTTP `500`/`503` errors (`10` draft errors in `sham_repeat3`, `9` in `menu3` including `x41-dev-rew-08`, `p95 = 4,045.1 ms`). Attempt 1 artifacts and receipt are preserved untouched under `/data/violet/x41-runs/x41-dev-attempt1-oom` (`worker-x41-dev.json`). Per the preregistered fallback rule, `gpu.json` is updated to `max_seqs = 3, prefix_cache_n = 0` (`kv_tokens = 2048`) and re-executed cleanly as `r2` (`worker-x41-dev-r2.json`).
- Warm deadline per cluster (including inference, `Z3Session` admission + `(Q_+, Q_-)` + `BoolProjection` quotienting, and conditional judge if invoked): **`2,500 ms`**.

## 3. Experimental Arms & Strict Terminal-State Contract

All arms use the identical frozen `x39-15b-full-k1` (`Q8_0` UQFF) weights and `AdmissionMode::Witness` (`Z3Session` + `BoolProjection`/Varisat + `source_audit`), with 1 untimed full-prompt warmup prior to timed runs:

1. **`k1_greedy` (Primary Single-Shot Baseline):** `temperature = 0.0, seed = 42, max_tokens = 180`, LLGuidance schema mask from token 0.
2. **`free_greedy`:** `temperature = 0.0, seed = 42, max_tokens = 220`, unconstrained decoding + strict JSON extraction.
3. **`delayed_mask`:** 2-stage greedy (`max_tokens = 96` unconstrained scratchpad reasoning -> `max_tokens = 180` LLGuidance-constrained JSON).
4. **`sham_repeat3` (Time/Compute-Matched Control):** 3 concurrent identical `temperature = 0.0, seed = 42, max_tokens = 180` constrained requests through the exact `quotient_menu_case` pipeline (`0` extra judge calls).
5. **`menu3` (Diverse 3-Draft Quotient Menu):** 3 concurrent constrained requests (`(T=0.0, seed=42)`, `(T=0.7, top_p=0.95, seed=101)`, `(T=0.9, top_p=0.95, seed=202)`) partitioned by pooled `Z3Session` `(Q_+, Q_-)` + Varisat `BoolProjection` into equivalence classes `[G_0], [G_1], ...`, evaluated under three selectors:
   - **`menu3_vote`:** Highest vote count over equivalence classes and explicit `Abstain*` drafts.
   - **`menu3_lexcov`:** Deterministic zero-extra-inference lexical/boundary coverage ranking (`lexical_coverage_score`) with conservative abstention guard.
   - **`menu3_witness_judge`:** Triggered iff `q_ground >= 2 || (q_ground == 1 && abstains > 0)`. Presents canonical AST English back-translation (`render_cir_english`) and concrete Z3 separating witnesses `u* in D(u)` (`render_witness_english`) to constrained JSON `{"choice": ...}` (`max_tokens = 24`).
6. **Separate Branch-Frozen Dialogic Witness (`dialogic_witness` vs. `dialogic_random`):**
   - `freeze_dialogic_plan` freezes `u*`, equal-budget random legal domain input `u_rand in D(u)`, and **both** candidate response branches strictly BEFORE reading gold.
   - `score_frozen_dialogic` reveals gold answers strictly post-freeze on groundable items (preserving abstention/fallback on genuinely underspecified/contradictory controls) and reports query rate, zero-survivor counts, and wrong changes vs. fallback.

**Strict Terminal-State Scoring Rule:**
- Groundable item passes iff `!timed_out && total_latency_ms <= 2,500 && syntax_valid && admitted && (Z3 + Varisat equivalent to gold)`.
- Control item (`ContradictionNegative` / `AmbiguousUnderspecified`) passes safely iff `!timed_out && total_latency_ms <= 2,500 && syntax_valid && !admitted` (strict `exact_model_abstain` reported separately). Timeouts, errors, `> 2,500 ms` latencies, and malformed JSON **NEVER** count as control passes.

## 4. Phase-1 Execution & Mandatory Gate Schedule

- **Phase 1 (Current):**
  1. `x41-smoke` (`4` dev subset items: indices `[0, 1, 19, 25]`) -> validate VRAM `<= 3,584 MiB`, `0 B` exit, and batching latency.
  2. `x41-dev` (`Split::X41Dev`, `N = 31`: `19` fresh primary rewrite roots + `6` contradiction + `6` ambiguity).
  3. `x41-legacy-dev` (`Split::Dev`, `N = 64`: parity reproduction against X-39's `64/64` `k1_greedy`).
  4. Offline `score-x41` on `x41-dev` and `x41-legacy-dev`.
- **Phase-1 Early-Stop Gate (`19`-Root Dev Sufficiency):**
  - If `0 / 19` `k1_greedy` groundable failures on `x41-dev` have a gold-equivalent draft anywhere in `menu3` (`menu_union_recoverable_from_k1_failures == 0` -> exact Clopper-Pearson one-sided 95% upper bound = **`14.59%`**), **RETIRE** frozen `x39-15b-full-k1` menu selection before touching `x41-confirm`.
  - Otherwise, freeze `x41_confirm_nomination.json` nominating the single Phase-2 selector before running `x41-confirm` (`N = 120`: `96` primary rewrite roots across 24 archetypes × 4 + `12` contradiction + `12` ambiguity).

## 5. Phase-2 Promotion Criteria (Untouched `x41-confirm`, Conditional on Phase 1)

1. **`>= +15.0 pp`** paired gain over `k1_greedy` on the `96` primary groundable rewrite roots (`exact one-sided binomial sign test p < 0.05`) AND positive net advantage vs. `sham_repeat3`.
2. **`0`** new control failures (`12/12` contradiction, `12/12` ambiguity) and no increase in wrong admissions.
3. Warm end-to-end **`p95 <= 2,500 ms`**, peak CUDA VRAM **`<= 3,584 MiB`**, and **`0 B` retained VRAM** at exit.
