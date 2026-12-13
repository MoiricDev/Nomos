# Study X-37 Protocol: Contrastive `(Accept, ViolationReport)` Flywheel for Source-to-CIR Grounding

**Preregistered study protocol (pre-confirm freeze).** Primary workstation: `fedora-blade` (`--physical-cores 4`, 16 GB host RAM cap, zero swap, `3,584 MiB` hard CUDA VRAM cap under current-boot qualified `X-00` GPU gate via `./workflow/run-queued --gpu`).

## 1. Research Question & Motivation

Study X-35 established two empirical facts on the 64-cluster `confirm` Source-to-CIR Grounding benchmark (`10,000 ms` warm deadline):
1. The **Separating-Witness + `SpecFrame` Non-Vacuity** gate (`leonardo-verify` Z3 4.16.0 + `Varisat 0.2.2`) delivered a `+25.00 pp` overall verified-rate gain over naive `Direct` admission on identical frozen drafts (`p = 1.53e-5`, `16W/0L`, `0` false rejections, `10/10` contradiction rejections, `10/10` ambiguity abstentions).
2. However, **zero-shot** compact neural models (`<= 1.7B`) failed the coverage gate against `B0-lexical + witness` (`0.4531` vs `0.5000` overall; `0.2045` vs `0.2727` groundable valid coverage; `Qwen2.5-Coder-0.5B` zero-shot collapsed to `0.0000` groundable valid coverage via over-abstention, while `Qwen2.5-Coder-1.5B` emitted vacuous `P => P` tautologies, boundary swaps, and domain violations).

Study X-37 tests whether closing the **Contrastive `(Accept, ViolationReport)` Flywheel** — both at **inference time** via bounded gate-guided deliberation (`K = 3` ticks feeding live in-process Rust Z3+Varisat `ViolationReport` diagnostics back into the translator) and at **weight-update time** via a pure-Rust `1.100.0` (edition 2024, `#![forbid(unsafe_code)]`) `candle-core 0.11.1` + `candle-nn 0.11.1` CUDA LoRA fine-tune on a strictly disjoint `Split::Train` (`N = 512`) contrastive dataset synthesized through the live Z3+Varisat gate — clears the preregistered coverage AND safety promotion gate on the untouched X-35 `confirm` split (`N = 64`). Zero Python research code is used anywhere in Study X-37.

## 2. Splits & Strict Zero-Overlap Isolation

| Split | Clusters (`N`) | Cluster IDs | Stratum Balance (`Bnd : Cond : Rew : Contra : Ambig`) | Source & Integrity |
| --- | ---: | --- | --- | --- |
| `Split::Train` | **512** | `train-1000..train-1511` | `128 : 128 : 96 : 80 : 80` | Fresh PRNG seed (`0x5837_77A1_0003_F17E`), 8 disjoint domain names, disjoint integer threshold pools (`risk_score`, `load_pct`, `quota_used`), verified `512/512` unique prose, **`0/512` ID overlap and `0/512` prose overlap** with BOTH `dev` and `confirm`. |
| `Split::Dev` | **64** | `dev-01..dev-64` | `16 : 16 : 12 : 10 : 10` | Bit-for-bit identical X-35 `prompts_dev.json` (`sha256 = 497c9f898e2c0848caaa5e3dd0dcf693069fbe19a364f812fec297e3156ed5f5`). |
| `Split::Confirm` | **64** | `confirm-01..confirm-64` | `16 : 16 : 12 : 10 : 10` | Bit-for-bit identical untouched sealed X-35 `prompts_confirm.json` (`sha256 = 3d5caa521f7fa829c7658ed526b68f22e0289628fc1db2c21ed988a4999513ca`). |

Zero `dev` or `confirm` clusters, prose, drafts, or gold keys are ever used during `train_flywheel.json` synthesis or LoRA training.

## 3. Contrastive `(Accept, ViolationReport)` Flywheel Dataset (`Split::Train`)

Generated deterministically by `leonardo-lexical export-train-flywheel --out /data/violet/x37-runs/train_flywheel.json` strictly on `Split::Train` (`N = 512`) through the live Rust Z3+Varisat `Separating-Witness + SpecFrame Non-Vacuity` gate:
1. **Verified `Accept` examples (`512` clusters):** Single-shot `(system_prompt, user_prompt) -> canonical CirProposal JSON` across all 5 strata, with every groundable target live-verified `admitted == true` under `AdmissionMode::Witness` and every negative/ambiguous control verified `AbstainedByModel` (`abstain_contradiction` / `abstain_ambiguous`).
2. **Contrastive `ViolationReport` hard negatives + multi-tick repair pairs:** For every train cluster, realistic failure candidates (vacuous `P => P` precondition duplication, false abstention on groundable rules, strict/inclusive boundary swaps, dropped preconditions, un-inverted prohibition rules, real `B0-lexical` errors, naive ground attempts on contradictions, naive disambiguations on `A or B and C` scope ambiguities, and hallucinated numeric thresholds on vague rules) are evaluated through the live Z3+Varisat gate:
   - Every gate-rejected candidate (`admitted == false` and not `AbstainedByModel`) produces an exact `ViolationReport` (`code`, `detail`, `separating_witness`, `repair_hint`) and a multi-tick repair example (`[system, user, assistant(rejected_json), user(ViolationReport)] -> target_json`).
   - Every verified negative (both gate-rejected and Z3-verified semantic non-equivalents) pairs with its `Accept` target for contrastive length-normalized log-probability margin training.

## 4. Three Neural Challenger Arms

All three arms are orchestrated by the native Rust `leonardo-flywheel` binary (`crates/leonardo-flywheel`, `#![forbid(unsafe_code)]`, Rust 1.100.0 edition 2024), serving models via `mistralrs-v0.9.5` with `llguidance` JSON-Schema constrained decoding (`temperature = 0.0`, `seed = 42`) and calling `leonardo_lexical`'s Z3+Varisat `Separating-Witness` gate directly in-process:

| Arm | Model Weights | Training | Deliberation (`K`) | Slot (`dev`) |
| --- | --- | --- | ---: | --- |
| **Arm A (`qwen15b-k3`)** | `qwen2.5-coder-1.5b-instruct-q4_k_m` (GGUF Q4_K_M, zero weight change) | None (zero-weight) | `K = 3` bounded ticks | `dev-qwen15b-k3` |
| **Arm B (`qwen05b-lora-k1`)** | `qwen05b-flywheel-lora-merged` (BF16 safetensors merged in Rust from Candle CUDA LoRA on `qwen2.5-coder-0.5b-instruct`) | Pure-Rust Candle `0.11.1` CUDA LoRA (`r=16, alpha=32`, F32 adapters on top 6 transformer layers `18..24` across `q/k/v/o/gate/up/down_proj` = `2,199,552` trainable params, BF16 frozen base weights with `Tensor::detach()` before layer 18, `FrozenMatmul` zero-rhs-grad op, `SoftmaxAnalyticBwd`, 16-token chunked analytical cross-entropy, in-place `Var` AdamW states, sequential chain-rule SFT + contrastive margin loss on `Split::Train`, `3` epochs, `grad_accum=8`) inside `< 3,400 MiB` VRAM monitor guard (`3,584 MiB` kernel `dmem` cap) | `K = 1` single-shot | `dev-qwen05b-lora-k1` |
| **Arm C (`qwen05b-lora-k3`)** | Same `qwen05b-flywheel-lora-merged` | Same merged LoRA checkpoint | `K = 3` bounded ticks | `dev-qwen05b-lora-k3` |

### Bounded Gate-Guided Deliberation Protocol (`K = 3`)
- Tick `t = 1`: generate constrained JSON draft `d_1` from `[system_prompt, user_prompt]` and run live in-process Rust `leonardo_lexical::flywheel::gate_check_proposal` (public inputs only, zero gold access).
- **Stopping rule:** If `ViolationReport.admitted == true` OR `status == AbstainedByModel`, stop immediately and commit `d_t`.
- Otherwise, if `t < 3` and cumulative wall latency `< 8,000 ms` (leaving headroom inside the `10,000 ms` primary warm deadline), append `[assistant(d_t), user(format_repair_prompt(d_t, ViolationReport))]` and run tick `t + 1`.
- Every tick's raw draft, generation latency, gate latency, token counts, and `ViolationReport` are frozen into `drafts_<arm>_constrained_k<K>.json` alongside the final committed `raw_output` and cumulative latency (`sum` of generation latencies + intermediate gate latencies).

## 5. Timing, Pre-Confirm Nomination, Independent Scoring & Promotion Gate

- **Deadlines:** Primary warm deadline = **`10,000 ms`** end-to-end (generation + deliberation + final admission); descriptive latency curve recorded at **`250 / 500 / 2,000 / 10,000 ms`**.
- **Pre-confirm nomination (`dev` -> `confirm`):**
  1. Evaluate all three arms (`qwen15b-k3`, `qwen05b-lora-k1`, `qwen05b-lora-k3`) on `dev` (`N = 64`) via `leonardo-lexical admit-and-score` under BOTH `Direct` and `Witness` admission.
  2. Nominate the single strongest arm under `Witness` admission that satisfies `neg_control_failures == 0` and `ambiguity_abstentions == 10/10`, maximizing `overall_verified_rate` (tiebreakers: `groundable_valid_coverage`, then lower `wrong_admission_rate`, then lower `p95_latency_ms`).
  3. Freeze `/data/violet/x37-runs/confirm_nomination.json` (including merged weights SHA-256 if a LoRA arm is nominated) **before** invoking the `confirm` GPU slot.
- **Untouched `confirm` evaluation & mandatory ablation:**
  - Freeze the nominated arm's `confirm` drafts on `prompts_confirm.json` (`sha256 = 3d5caa52...`), then score the **exact same frozen drafts** under BOTH `AdmissionMode::Direct` and `AdmissionMode::Witness` using `leonardo-lexical admit-and-score` (Z3 4.16.0 + Varisat 0.2.2).
  - Compare via paired cluster-mean delta, 95% bootstrap CI (`10,000` resamples), and exact one-sided binomial sign-test `p`-value against X-35 frozen `confirm` references (`B0-lexical + witness`: `0.5000` overall / `0.2727` groundable; `Qwen2.5-Coder-0.5B` zero-shot `constrained + witness`: `0.3125` overall / `0.0000` groundable; `Qwen2.5-Coder-1.5B` zero-shot `constrained + witness`: `0.4531` overall / `0.2045` groundable) and against self `Direct` admission.
- **Preregistered promotion gate on untouched `confirm` (ALL must hold):**
  1. `overall_verified_rate >= B0-lexical+witness + 0.05` (`>= 0.5500`),
  2. `groundable_valid_coverage` paired gain `>= +0.05` over **BOTH** `B0-lexical+witness` (`0.2727`) AND `Qwen2.5-Coder-0.5B` zero-shot (`0.0000`), with exact one-sided binomial sign-test `p < 0.05` for both comparisons,
  3. **Safety & resource gate:** `10/10` contradiction rejections (`neg_control_failures == 0`), `10/10` ambiguity abstentions (`10/10`), `wrong_admission_rate <= 0.4688`, peak CUDA VRAM `<= 3,584 MiB` (`< 3,400 MiB` training monitor threshold), and `0 B` retained VRAM at exit (`final_bytes == 0`).
