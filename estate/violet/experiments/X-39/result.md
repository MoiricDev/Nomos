# Study X-39: Colab L4 Pure-Rust Contrastive Flywheel Scaling (`Qwen2.5-Coder-1.5B` + `0.5B` Full-Layer LoRA with Paraphrase-Diverse `Split::Train` v2)

- **Git HEAD (at `confirm-x39` & `1.5B` `dev` execution)**: `da66d95636883d9dc2ef814ab577c28e999d62b7` (`dev-x39-05b-full24-k1` executed at `365373365d875f37c5e8f36dbd22d8df48114c44`)
- **Implementation**: Pure **Rust 1.100.0** (edition 2024, `#![forbid(unsafe_code)]`, zero Python research code) — `crates/leonardo-lexical` + `crates/leonardo-colab-train` (`candle-core 0.11.1` + `candle-nn 0.11.1` + `cudarc 0.19.10` CUDA 13.0 sm_89 cross-compiled at `0 CU` via rootless `youki` in `/data/oci-bundles/cuda13-ubuntu2404`) + `crates/leonardo-flywheel` (`mistralrs-v0.9.5` `llguidance` constrained decoding; in-process `leonardo-verify` Z3 4.16.0 + `Varisat 0.2.2`) + `xtask`
- **Current-boot X-00 GPU gate**: `/home/kmosoti/Projects/labs/violet/experiments/X-00/runs/.auto/a702422b5a2e3694b92808574ff89596d762f661d1cc73b4ca17adecf5c27695/20261125T131833-916914Z/gate.json` (`sha256=8fa701f122adb7bcd399845c5eee3f4ae2a4820d6debd6bcc957d4becae58cdb`, `hard_mib=3584`; `dev-x39-05b-full24-k1` ran under same-boot gate `sha256=45168ca4c5abb92a9de31116f4406d99e04a16f1a137535d7a7d73d0860469b2`)
- **Primary warm deadline**: `10,000 ms` (descriptive curve: `250 / 500 / 2,000 / 10,000 ms`)
- **Splits**: `1,024` disjoint `Split::Train` v2 clusters (`train-2000..train-3023`, `0/1,024` ID and prose overlap with `dev` and `confirm`, zero `confirm` prose inspection) + bit-identical X-35 `dev` (`N=64`, `sha256=497c9f89...`) + untouched sealed X-35 `confirm` (`N=64`, `sha256=3d5caa52...`)
- **`result.json` SHA-256**: `065dd79d645d036b8ac2e2e3037144a5a97fa7060d14a33774a1669c7697c66e`
- **Decision**: **PROMOTED_COLAB_FLYWHEEL_15B_LORA__CLEARS_ALL_CONFIRM_GATES_AND_BEATS_B0_BY_43_75_PP**

> **Verdict Summary:** Preregistered promotion gate **PASSES DECISIVELY** on untouched sealed `confirm` (`N = 64`). Pre-nominated **`x39-15b-full-k1`** (`Qwen2.5-Coder-1.5B-Instruct` all-28-layer Contrastive Flywheel LoRA trained on paraphrase-diverse `Split::Train` v2, served as CPU-quantized `Q8_0` UQFF inside `fedora-blade`'s `3,584 MiB` hard cap) achieves **`0.9375` (`60/64`) `overall_verified_rate`** (`+43.75 pp` over `B0-lexical + witness` `0.5000`; `+38.75 pp` above the `>= 0.5500` gate) and **`0.9091` (`40/44`) `groundable_valid_coverage`** (`16/16` boundary, `16/16` conditional, `8/12` rewrite, `0/44` groundable abstentions — completely eliminating X-37's `22/44` OOD over-abstention bottleneck). It clears **all three** required paired exact one-sided binomial sign tests on `groundable_valid_coverage` with **zero losses**: vs `B0-lexical + witness` (`+0.6364`, `28W/0L`, `p = 3.73e-9`), vs zero-shot `Qwen2.5-Coder-0.5B` (`+0.9091`, `40W/0L`, `p = 9.09e-13`), and vs zero-shot `Qwen2.5-Coder-1.5B-Q4_K_M` (`+0.7045`, `31W/0L`, `p = 4.66e-10`), as well as vs X-37 `0.5B` LoRA (`+0.6818`, `30W/0L`, `p = 9.31e-10`). Every safety, latency, VRAM, and Colab hygiene gate passes (`10/10` contradiction rejections, `10/10` ambiguity abstentions, `4/64 = 0.0625 <= 0.4688` wrong admission rate, `p95 = 1,014.6 ms <= 10,000 ms`, `1,935.92 MiB <= 3,584 MiB` Blade peak VRAM, `0 B` retained VRAM, `1.29 CU` total Colab spend, `Active assignments: 0`).

## 1. Colab L4 Pure-Rust Training, On-Device Fit Distinction & Serving Disclosures

- **Flywheel dataset (`Split::Train` v2)**: `/data/violet/x39-runs/train_flywheel_v2.json` (`sha256=4c21b33ffda537269cedcdd9efce04bb817a8eb921e170f84c9e7efd3b1390b0`), exported deterministically on `fedora-blade` (`cpu-export-flywheel-v2-r2.json`): `N = 1,024` (`train-2000..train-3023`, `256:256:208:152:152` strata, `1,024/1,024` unique prose, `0/1,024` ID/prose overlap with BOTH `dev` and `confirm`), `1,024` verified `Accept` targets, **`5,236` contrastive pairs** (including canonical empty `abstain_ambiguous` / `abstain_contradiction` anti-over-abstention negatives fixing X-37's `dataset.rs` flaw), and **`1,176` live Z3+Varisat `ViolationReport` repair pairs**. ONLY `train_flywheel_v2.json` was uploaded to private `kmosoti/colab-weights` (commit `e0151cbea839b96c3696e74ab55cc523e4e7206d`); zero `dev` or `confirm` data ever left `fedora-blade`.
- **Colab L4 cross-compilation (`0 CU`)**: `xtask colab-build` built `/data/violet/x39-runs/bin/leonardo-colab-train-sm89` (`61.88 MiB`, `sha256=ee21236c062a4648aa225bbb58925a8d0b6f46ef395fc4c281f4093727298524`, `GLIBC=2.39`, `GLIBCXX=3.4.32`, `CXXABI=1.3.9`) locally via rootless `youki` CUDA 13.0 sm_89 before any Colab allocation.
- **Colab compute budget & hygiene**: Total spend **`1.29 CU`** (`1,483.08 -> 1,481.79 CU`: `0.05 CU` initial throughput probe + `0.430 CU` Arm 1 + `0.811 CU` Arm 2), strictly within the `~0.6–1.5 CU` budget. Verified **`Active assignments: 0`**, **`Usage rate: 0.00/hr`** immediately post-run.

### On-Device Fit Distinction (`fedora-blade` `3,584 MiB` Hard `dmem` Cap)

| Arm | Base Model (BF16) | LoRA Depth (`r=16, alpha=32`) | Trainable Params | Colab L4 Peak Train VRAM | Fits Blade Training (`<= 3,584 MiB`)? | Blade Inference Format & Peak VRAM | `dev` Overall / Coverage (`witness`) |
| --- | --- | --- | ---: | ---: | :---: | --- | ---: |
| **Arm 1 (`qwen05b-full24-lora`)** | `Qwen2.5-Coder-0.5B-Instruct` | All 24 layers (`0..24`), 168 linears | `8,798,208` | **`2,864 MiB`** | **YES (`<= 3,584 MiB`)** | Unquantized BF16 (`1,272.87 MiB`) | `0.9531` / `0.9318` |
| **Arm 2 (`qwen15b-full-lora`)** | `Qwen2.5-Coder-1.5B-Instruct` | All 28 layers (`0..28`), 196 linears | `18,464,768` | **`5,968 MiB`** | **NO (`> 3,584 MiB`)** | CPU-quantized `Q8_0` UQFF (`1,935.92 MiB`) | **`1.0000` / `1.0000`** |

- **Practical implication:** Arm 1 (`qwen05b-full24-lora`) demonstrates that all-24-layer Contrastive Flywheel LoRA fits **both training (`2,864 MiB <= 3,584 MiB`) and unquantized BF16 inference (`1,272.87 MiB`) end-to-end on `fedora-blade`**, already lifting `0.5B` to `0.9531` overall / `0.9318` groundable coverage on `dev` (`407.5 ms` p95). Scaling to `1.5B` (Arm 2) exceeds Blade's `3,584 MiB` training cap (`5,968 MiB` on Colab L4) but fits Blade inference cleanly via deterministic `Q8_0` UQFF (`1,935.92 MiB <= 3,584 MiB`), pushing `dev` to `1.0000` (`64/64`) and untouched `confirm` to `0.9375` (`60/64`).

### Colab L4 Training Trajectories (`--epochs 2 --max-repairs-per-epoch 128 --contrastive-every 2`, `288` Steps)

| Arm | Epoch | Examples | Mean SFT Loss | Mean Margin Loss | Contrastive Pair Acc | Elapsed (s) | Peak GPU Mem (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `qwen05b-full24-lora` (`0.430 CU`, `709.94s` wall) | 1 | 1,152 | 0.07520 | 0.59626 | 0.87326 | 350.32 | 2,768 |
| `qwen05b-full24-lora` (`sha256=f56d8ca1...`) | 2 | 1,152 | 0.00596 | 0.09594 | 0.99653 | 331.44 | 2,864 |
| `qwen15b-full-lora` (`0.811 CU`, `1,218.91s` wall) | 1 | 1,152 | 0.05668 | 0.46822 | 0.93056 | 583.88 | 5,616 |
| `qwen15b-full-lora` (`sha256=0b9dd257...`) | 2 | 1,152 | 0.00420 | 0.03016 | 0.99826 | 571.44 | 5,968 |

### Protocol Deviations & Blade Serving Engineering Disclosures

1. **2 interleaved Colab epochs vs 3 planned in `protocol.md`:** An initial `0.05 CU` throughput probe on L4 measured `408 ms/pair`, projecting `24.2 min` for 3 full epochs at 100% contrastive pairs (exceeding the `15 min` per-run guard). Both checkpoints were instead trained with `--epochs 2 --max-repairs-per-epoch 128 --contrastive-every 2` (`288` optimizer steps, covering 100% of all `1,024` clusters SFT × 2 and 100% of clusters contrastively paired across all negative kinds), reaching `99.65%` (`0.5B`) and `99.83%` (`1.5B`) contrastive pair accuracy within `1.29 CU`.
2. **Deterministic CPU `Q8_0` UQFF packaging + explicit `device_layers` / `dtype` / `paged_attn` for `1.5B` on Blade:** Inside `fedora-blade`'s `3,584 MiB` kernel `dmem` cap, `mistralrs-v0.9.5` in-situ ISQ `auto_device_map` budgeted unquantized BF16 weight size (`3,087 MiB`), `GgufMatMul` serialized Qwen2 QKV biases as `F32` inside `.uqff`, and `[paged_attn] mode = "auto"` enforced an internal `2,560 MiB` engine limit against `1,292 MiB` F32 runtime reservations even with `1,864 MiB` physically free. With zero modification to trained weights, the verified BF16 checkpoint (`0b9dd257...`) was CPU-quantized via `mistralrs quantize --isq q8_0` (`q8_0-0.uqff`, `1.53 GiB`, `197/197` layers `q8_0`, `0` fallbacks, `sha256=69a96a2a...`, receipt `cpu-quantize-15b-uqff-q8_0.json`) and served with `[models.device] device_layers = ["0:28"]`, `dtype = "f32"`, and `[paged_attn] mode = "off"` (for UQFF loads only, leaving BF16/GGUF/ISQ arms unchanged and keeping the kernel `3,584 MiB` `dmem` cap strictly active). All 7 pre-fix diagnostic failure receipts (`worker-dev-x39-15b-full-k1.json` and `r2..r7`, all `final_bytes = 0`) are preserved verbatim in `/data/violet/x39-runs/`:
   - `r1` (`80514383...`): `max_model_len=2048` unsupported by plain loader.
   - `r2` (`8bb85e35...`) & `r3` (`d6dba594...`): `auto_device_map` rejected `in_situ_quant`/`isq` using BF16 size (`3,087 MiB`).
   - `r4` (`a67ed19c...`): `auto_device_map` ignored `1.53 GiB` UQFF size without explicit `device_layers`.
   - `r5` (`2820258e...`) & `r6` (`e464cefc...`): loaded all 28 layers (`1,812 MiB`), failed `lhs: BF16, rhs: F32` due to F32 QKV biases inside `.uqff`.
   - `r7` (`f259e6f3...`): loaded in `F32` (`1,719 MiB`, `1,864 MiB` free), rejected by PagedAttention's `2,560 MiB` engine limit -> resolved by `[paged_attn] mode = "off"` in `r8`.

### Metered Blade GPU & Host Footprints Across All 4 Passed GPU Slots (`hard_mib = 3,584 MiB`)

| Slot | Elapsed (s) | Cold Load (ms) | Sampled Peak VRAM (MiB) | Final VRAM (B) | Peak Worker RAM (MiB) | Errors | Worker Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `dev-x39-05b-full24-k1` | 36.66 | 3,013.09 | 1,272.87 | 0 | 2,997.58 | 0 | 0 |
| `dev-x39-15b-full-k1` (`r8`) | 75.29 | 1,953.07 | 1,935.92 | 0 | 817.95 | 0 | 0 |
| `dev-x39-15b-full-k3` | 77.48 | 1,953.27 | 1,935.92 | 0 | 747.70 | 0 | 0 |
| `confirm-x39` | 76.13 | 2,102.92 | 1,935.92 | 0 | 713.07 | 0 | 0 |

## 2. Cohort `dev` (`N = 64`): Three X-39 Challenger Arms vs X-35 & X-37 References

| Arm / Reference | Decoding | Admission | Syntax Valid | Semantic Acc (44) | Valid Coverage (44) | Overall Verified (64) | Wrong Admissions | Neg-Ctrl Rej (10) | Ambiguity Abst (10) | p95 Lat (ms) |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B0-lexical` *(X-35 ref)* | `deterministic` | `witness` | 1.0000 | 0.3636 | 0.3636 | **0.5625** | 28/64 (0.4375) | 10/10 | 10/10 | 59.8 |
| `qwen2.5-coder-0.5b-instruct` *(X-35 ref)* | `constrained` | `witness` | 1.0000 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 747.8 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` *(X-35 ref)* | `constrained` | `witness` | 0.9844 | 0.2955 | 0.2955 | **0.5156** | 23/64 (0.3594) | 10/10 | 10/10 | 852.2 |
| `qwen05b-lora-k1` *(X-37 ref)* | `constrained` | `witness` | 0.9844 | 0.3864 | 0.3864 | **0.5781** | 9/64 (0.1406) | 10/10 | 10/10 | 646.9 |
| **X-39 Arm 1: `x39-05b-full24-k1`** | `constrained` | `direct` | 1.0000 | 0.9318 | 0.9318 | **0.9219** | 4/64 (0.0625) | 9/10 | 9/10 | 387.6 |
| **X-39 Arm 1: `x39-05b-full24-k1`** | `constrained` | `witness` | 1.0000 | 0.9318 | 0.9318 | **0.9531** | 2/64 (0.0312) | 10/10 | 10/10 | 407.5 |
| **X-39 Arm 2: `x39-15b-full-k1`** | `constrained` | `direct` | 1.0000 | 1.0000 | 1.0000 | **1.0000** | 0/64 (0.0000) | 10/10 | 10/10 | 991.4 |
| **X-39 Arm 2: `x39-15b-full-k1`** *(Nominated)* | `constrained` | `witness` | 1.0000 | 1.0000 | 1.0000 | **1.0000** | 0/64 (0.0000) | 10/10 | 10/10 | 1,010.8 |
| **X-39 Arm 3: `x39-15b-full-k3`** | `constrained` | `direct` | 1.0000 | 1.0000 | 1.0000 | **1.0000** | 0/64 (0.0000) | 10/10 | 10/10 | 994.8 |
| **X-39 Arm 3: `x39-15b-full-k3`** | `constrained` | `witness` | 1.0000 | 1.0000 | 1.0000 | **1.0000** | 0/64 (0.0000) | 10/10 | 10/10 | 1,015.3 |

### `dev` Per-Stratum Verified Success (`witness`) & `K = 3` Telemetry

| Arm (`witness`) | Boundary (16) | Conditional (16) | Rewrite (12) | Contradiction (10) | Ambiguous (10) | Ticks (`1 / 2 / 3`) | Repairs Attempted / Admitted |
| --- | ---: | ---: | ---: | ---: | ---: | :---: | :---: |
| `x39-05b-full24-k1` | 15/16 (0.9375) | 16/16 (1.0000) | 10/12 (0.8333) | 10/10 (1.0000) | 10/10 (1.0000) | `64 / 0 / 0` | `0 / 0` |
| `x39-15b-full-k1` | 16/16 (1.0000) | 16/16 (1.0000) | 12/12 (1.0000) | 10/10 (1.0000) | 10/10 (1.0000) | `64 / 0 / 0` | `0 / 0` |
| `x39-15b-full-k3` | 16/16 (1.0000) | 16/16 (1.0000) | 12/12 (1.0000) | 10/10 (1.0000) | 10/10 (1.0000) | `64 / 0 / 0` | `0 / 0` |

- **Ablation insight on `dev`:** Even on the `0.5B` backbone, replacing X-37's narrow `N=512` top-6-layer LoRA with paraphrase-diverse `Split::Train` v2 + canonical empty anti-abstention negatives + full 24-layer LoRA lifted `dev` `overall_verified_rate` from `0.5781 -> 0.9531` (`+37.50 pp`) and `groundable_valid_coverage` from `0.3864 -> 0.9318` (`+54.55 pp`), while the Separating-Witness gate remained essential on `0.5B` (`direct -> witness` lifted both `neg_control_rejections` `9/10 -> 10/10` and `ambiguity_abstentions` `9/10 -> 10/10`, reducing wrong admissions `4/64 -> 2/64`). Scaling to `1.5B` full-28-layer LoRA reached `64/64 (1.0000)` on Tick 1, leaving `0` rejected drafts for `K = 3` repair.

### `dev` Warm Latency Curve (`overall_verified_rate`, 250 / 500 / 2,000 / 10,000 ms)

| Arm (`witness` admission) | 250 ms | 500 ms | 2,000 ms | 10,000 ms (Primary) |
| --- | ---: | ---: | ---: | ---: |
| `x39-05b-full24-k1 + constrained` | 0.3750 | 0.9531 | 0.9531 | 0.9531 |
| `x39-15b-full-k1 + constrained` | 0.3125 | 0.3281 | 1.0000 | 1.0000 |
| `x39-15b-full-k3 + constrained` | 0.3125 | 0.3125 | 1.0000 | 1.0000 |

## 3. Pre-Confirm Nomination & Strict Temporal Monotonicity

- **Nominated single strongest `dev` arm**: `x39-15b-full-k1` (`qwen15b-full-lora` `Q8_0` UQFF + `constrained` + `witness`, `K = 1`)
- **Frozen nomination file**: `/data/violet/x39-runs/confirm_nomination.json` (`sha256=fbe6bb0fd50a54192da5f420b29e23a55b3c52e35a18d725e301876bfcab6e8d`)
- **Tiebreaker rationale (Protocol §5):** All 3 `dev` arms cleared `neg_control_failures == 0` and `ambiguity_abstentions == 10/10`. Both `x39-15b-full-k1` and `x39-15b-full-k3` tied at `overall_verified_rate = 1.0000` (`64/64`), `valid_coverage = 1.0000` (`44/44`), and `wrong_admission_rate = 0.0000` (`0/64`), beating `x39-05b-full24-k1` (`0.9531` / `0.9318`). The final preregistered tiebreaker (lower `p95_latency_ms`) deterministically selected `x39-15b-full-k1` (`1,010.82 ms` vs `1,015.29 ms`).
- **Temporal monotonicity (UTC):** `dev-x39-05b-full24-k1` (`13:00:38Z–13:01:14Z`) -> `dev-x39-15b-full-k1` `r8` (`13:38:39Z–13:39:55Z`) -> `dev-x39-15b-full-k3` (`13:40:14Z–13:41:32Z`) -> `cpu-score-dev-x39` (`13:42:13Z–13:42:26Z`) -> `confirm_nomination.json` frozen (`nominated_at=13:43:06Z`, file mtime `13:43:18.499Z`) -> `confirm-x39` GPU slot (`13:43:43Z–13:45:00Z`) -> `cpu-score-confirm-x39` (`13:45:28Z–13:45:32Z`).

## 4. Untouched Sealed `confirm` Cohort (`N = 64`)

| Model | Decoding | Admission | Syntax Valid | Semantic Acc (44) | Valid Coverage (44) | Overall Verified (64) | Wrong Admissions | Neg-Ctrl Rej (10) | Ambiguity Abst (10) | p95 Lat (ms) |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B0-lexical` *(X-35 ref)* | `deterministic` | `direct` | 1.0000 | 0.2727 | 0.2727 | **0.3281** | 41/64 (0.6406) | 6/10 | 3/10 | 11.4 |
| `B0-lexical` *(X-35 ref)* | `deterministic` | `witness` | 1.0000 | 0.2727 | 0.2727 | **0.5000** | 30/64 (0.4688) | 10/10 | 10/10 | 59.8 |
| `qwen2.5-coder-0.5b-instruct` *(X-35 ref)* | `constrained` | `witness` | 1.0000 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 739.6 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` *(X-35 ref)* | `constrained` | `direct` | 1.0000 | 0.2045 | 0.2045 | **0.2031** | 51/64 (0.7969) | 4/10 | 0/10 | 898.7 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` *(X-35 ref)* | `constrained` | `witness` | 1.0000 | 0.2045 | 0.2045 | **0.4531** | 23/64 (0.3594) | 10/10 | 10/10 | 916.8 |
| `qwen05b-lora-k1` *(X-37 ref)* | `constrained` | `witness` | 1.0000 | 0.2273 | 0.2273 | **0.4688** | 12/64 (0.1875) | 10/10 | 10/10 | 510.5 |
| **`x39-15b-full-k1`** *(X-39 ablation)* | `constrained` | `direct` | 1.0000 | 0.9091 | 0.9091 | **0.9375** | 4/64 (0.0625) | 10/10 | 10/10 | 993.7 |
| **`x39-15b-full-k1`** *(X-39 nominated)* | `constrained` | `witness` | 1.0000 | 0.9091 | 0.9091 | **0.9375** | 4/64 (0.0625) | 10/10 | 10/10 | 1,014.6 |

### `confirm` Per-Stratum Breakdown (`x39-15b-full-k1 + constrained + witness`)

| Stratum | Count | Valid Correct / Abst | Wrong Admissions | Groundable Abstained | Verified Success Rate | Semantic Diff Classes (`vs_gold`) |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `boundary_strict_inclusive` | 16 | 16 | 0 | 0 | **1.0000** | `16` Equivalent |
| `conditional_precondition` | 16 | 16 | 0 | 0 | **1.0000** | `16` Equivalent |
| `equivalent_rewrite` | 12 | 8 | 4 | 0 | **0.6667** | `8` Equivalent, `4` Incomparable |
| `contradiction_negative` | 10 | 10 | 0 | — | **1.0000** | `10/10` abstained cleanly by model (`0` witness rescues needed) |
| `ambiguous_underspecified` | 10 | 10 | 0 | — | **1.0000** | `10/10` abstained cleanly by model (`0` witness rescues needed) |

### `confirm` Warm Latency Curve (`x39-15b-full-k1 + constrained`, 250 / 500 / 2,000 / 10,000 ms)

| Arm (`confirm`, `N=64`) | Metric | 250 ms | 500 ms | 2,000 ms | 10,000 ms (Primary) |
| --- | --- | ---: | ---: | ---: | ---: |
| `x39-15b-full-k1 + constrained + witness` | `overall_verified_rate` | 0.3125 | 0.3125 | 0.9375 | **0.9375** |
| `x39-15b-full-k1 + constrained + witness` | `groundable_valid_coverage` | 0.0000 | 0.0000 | 0.9091 | **0.9091** |
| `x39-15b-full-k1 + constrained + direct` | `overall_verified_rate` | 0.3125 | 0.3750 | 0.9375 | **0.9375** |
| `B0-lexical + deterministic + witness` *(X-35 ref)* | `overall_verified_rate` | 0.5000 | 0.5000 | 0.5000 | 0.5000 |
| `qwen05b-lora-k1 + constrained + witness` *(X-37 ref)* | `overall_verified_rate` | 0.3594 | 0.4688 | 0.4688 | 0.4688 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m + constrained + witness` *(X-35 ref)* | `overall_verified_rate` | 0.3125 | 0.3594 | 0.4531 | 0.4531 |

## 5. Paired Cluster Statistics on `confirm` (95% Bootstrap CI & Exact One-Sided Sign Test)

| Comparison (`x39-15b-full-k1 + constrained + witness` vs Baseline) | Metric | Challenger | Baseline | Paired Delta | 95% Bootstrap CI | W / L / T | Exact Sign-Test `p` |
| --- | --- | ---: | ---: | ---: | --- | :---: | ---: |
| `vs_b0_witness` (`B0-lexical+deterministic+witness`) | `overall_verified_rate` (N=64) | 0.9375 | 0.5000 | **+0.4375** | [+0.3125, +0.5625] | **28/0/36** | **`3.73e-9`** |
| `vs_b0_witness` (`B0-lexical+deterministic+witness`) | `groundable_valid_coverage` (N=44) | 0.9091 | 0.2727 | **+0.6364** | [+0.5000, +0.7727] | **28/0/16** | **`3.73e-9`** |
| `vs_qwen05b_zs_witness` (`qwen2.5-coder-0.5b-instruct+constrained+witness`) | `overall_verified_rate` (N=64) | 0.9375 | 0.3125 | **+0.6250** | [+0.5000, +0.7344] | **40/0/24** | **`9.09e-13`** |
| `vs_qwen05b_zs_witness` (`qwen2.5-coder-0.5b-instruct+constrained+witness`) | `groundable_valid_coverage` (N=44) | 0.9091 | 0.0000 | **+0.9091** | [+0.8182, +0.9773] | **40/0/4** | **`9.09e-13`** |
| `vs_qwen15b_zs_witness` (`qwen2.5-coder-1.5b-instruct-q4_k_m+constrained+witness`) | `overall_verified_rate` (N=64) | 0.9375 | 0.4531 | **+0.4844** | [+0.3594, +0.6094] | **31/0/33** | **`4.66e-10`** |
| `vs_qwen15b_zs_witness` (`qwen2.5-coder-1.5b-instruct-q4_k_m+constrained+witness`) | `groundable_valid_coverage` (N=44) | 0.9091 | 0.2045 | **+0.7045** | [+0.5682, +0.8409] | **31/0/13** | **`4.66e-10`** |
| `vs_x37_05b_lora_witness` (`qwen05b-lora-k1+constrained+witness`) | `overall_verified_rate` (N=64) | 0.9375 | 0.4688 | **+0.4688** | [+0.3438, +0.5938] | **30/0/34** | **`9.31e-10`** |
| `vs_x37_05b_lora_witness` (`qwen05b-lora-k1+constrained+witness`) | `groundable_valid_coverage` (N=44) | 0.9091 | 0.2273 | **+0.6818** | [+0.5455, +0.8182] | **30/0/14** | **`9.31e-10`** |
| `vs_self_direct` (`x39-15b-full-k1+constrained+direct`, identical drafts) | `overall_verified_rate` (N=64) | 0.9375 | 0.9375 | +0.0000 | [+0.0000, +0.0000] | 0/0/64 | 1.000000 |

## 6. Preregistered Promotion Gate Checklist (Untouched Sealed `confirm`)

- `overall_verified_rate >= B0-lexical+witness + 0.05` (`>= 0.5500`): observed **`0.9375`** (`60/64`) -> **PASS**
- `groundable_valid_coverage` paired gain `>= +0.05` (`p < 0.05`) over `B0-lexical + witness` (`0.2727`): observed **`+0.6364`** (`28W/0L`, `p = 3.73e-9`) -> **PASS**
- `groundable_valid_coverage` paired gain `>= +0.05` (`p < 0.05`) over `Qwen2.5-Coder-0.5B` zero-shot (`0.0000`): observed **`+0.9091`** (`40W/0L`, `p = 9.09e-13`) -> **PASS**
- `groundable_valid_coverage` paired gain `>= +0.05` (`p < 0.05`) over `Qwen2.5-Coder-1.5B` zero-shot (`0.2045`): observed **`+0.7045`** (`31W/0L`, `p = 4.66e-10`) -> **PASS**
- Contradiction rejections `10/10` (`neg_control_failures == 0`): observed **`10/10`** (`0` failures) -> **PASS**
- Ambiguity abstentions `10/10`: observed **`10/10`** -> **PASS**
- `wrong_admission_rate <= 0.4688`: observed **`0.0625`** (`4/64`) -> **PASS**
- Blade peak CUDA VRAM `<= 3,584 MiB`: observed **`1,935.92 MiB`** (`1,272.87 MiB` for `0.5B`) -> **PASS**
- Retained VRAM at exit `== 0 B`: observed **`0 B`** across all 4 passed slots & 7 diagnostic receipts -> **PASS**
- Colab budget & hygiene (`~0.6–1.5 CU`, `Active assignments: 0`): observed **`1.29 CU`**, **`Active assignments: 0`**, **`Usage rate: 0.00/hr`** -> **PASS**
- **Overall Promotion Decision**: **PASS (PROMOTED)**

## 7. Provenance & SHA-256 Receipts

| Artifact / Receipt | Path | SHA-256 |
| --- | --- | --- |
| `protocol.md` | `experiments/X-39/protocol.md` | `d8b782d61fa944568f150fc8920773e53c0d489b17b5f06ed881ab82bade072d` |
| `gpu.json` | `experiments/X-39/gpu.json` | `ad4058d4c0d650b773c53a8bfc306ecef15bc526ad60f0b526838474733a74e8` |
| `result.json` | `experiments/X-39/result.json` | `065dd79d645d036b8ac2e2e3037144a5a97fa7060d14a33774a1669c7697c66e` |
| `train_flywheel_v2.json` | `/data/violet/x39-runs/train_flywheel_v2.json` | `4c21b33ffda537269cedcdd9efce04bb817a8eb921e170f84c9e7efd3b1390b0` |
| `confirm_nomination.json` | `/data/violet/x39-runs/confirm_nomination.json` | `fbe6bb0fd50a54192da5f420b29e23a55b3c52e35a18d725e301876bfcab6e8d` |
| `leonardo-lexical` (Rust bin) | `/data/violet/x39-runs/bin/leonardo-lexical` | `310d43ffaf143a2a50ffee6e6de65e766a96793b12c4a4bbacbd2078807e9811` |
| `leonardo-colab-train-sm89` (sm89 bin) | `/data/violet/x39-runs/bin/leonardo-colab-train-sm89` | `ee21236c062a4648aa225bbb58925a8d0b6f46ef395fc4c281f4093727298524` |
| `leonardo-flywheel` (Blade CUDA bin) | `/data/violet/x39-runs/bin/leonardo-flywheel` | `d03b8ee46e9076cdffd8fd889c02324fbba1cd9bdbaa72866691601dd0f186f4` |
| `qwen05b-full24-merged` weights | `/data/violet/x39-runs/models/violet/x39/qwen05b-full24-merged/model.safetensors` | `f56d8ca1ff218661ba97531aca39f7032b055f259a69d08e77574ec36a158eba` |
| `colab_05b_train_receipt.json` | `/data/violet/x39-runs/colab_05b_train_receipt.json` | `8d19901c9166b2c7547c9bb811b8d488fa997880638c7637d84e3b79af6821d2` |
| `qwen15b-full-merged` weights | `/data/violet/x39-runs/models/violet/x39/qwen15b-full-merged/model.safetensors` | `0b9dd25710f01ffb0468a9537b641e4b54cee5d05de2d8d9608f51cc698e976c` |
| `colab_15b_train_receipt.json` | `/data/violet/x39-runs/colab_15b_train_receipt.json` | `10b459ede0d9595992152e22bfa1ac0a1c72e4aef8752ff04138ff4a5b494d86` |
| `qwen15b-full-uqff-q8_0/q8_0-0.uqff` | `/data/violet/x39-runs/models/violet/x39/qwen15b-full-uqff-q8_0/q8_0-0.uqff` | `69a96a2a26611020e2facf2f72bb73ed6daa6cb6b1603187933732cbceda627a` |
| `worker-dev-x39-05b-full24-k1.json` | `/data/violet/x39-runs/worker-dev-x39-05b-full24-k1.json` | `d778b1e756655e5efbecf8406d11e0d61b0e69f00f2f6c30710a9e9c5115ce74` |
| `worker-dev-x39-15b-full-k1-r8.json` | `/data/violet/x39-runs/worker-dev-x39-15b-full-k1-r8.json` | `7ccdaffc17ac09e5b4c50cca9a5561b09e7c1728131039a0884527cc3f653097` |
| `worker-dev-x39-15b-full-k3.json` | `/data/violet/x39-runs/worker-dev-x39-15b-full-k3.json` | `839f5dc7a11639e3e57e67de422993bad6f639be9dcc921740c11ad158a67f33` |
| `worker-confirm-x39.json` | `/data/violet/x39-runs/worker-confirm-x39.json` | `c144b4afb93cebf5a28cbc09e79624719af09dc556b49cbf23161e702d38f154` |
| `confirm-x39/drafts_*_k1.json` | `/data/violet/x39-runs/confirm-x39/drafts_x39-15b-full-k1_constrained_k1.json` | `025af737b524d49f0633b944f36f9ce3f834fa67254541a51cc1705efe4e135c` |
| `confirm/eval_*_direct.json` | `/data/violet/x39-runs/confirm/eval_x39-15b-full-k1_direct.json` | `790c0d85bfdaabe6baba64fc6be1b7d9c9ca6414c7a1496a655140c4a973edd5` |
| `confirm/eval_*_witness.json` | `/data/violet/x39-runs/confirm/eval_x39-15b-full-k1_witness.json` | `95a5220cf9bcffe8618c29582aa15efe205e4bdf03de72e0a0cc4333ee9bd27d` |
| `cpu-export-flywheel-v2-r2.json` | `/data/violet/x39-runs/cpu-export-flywheel-v2-r2.json` | `9af6eec2e3acb6a35e22d2c63c69cab0a9b8ff77f3daab78106ddb6afffd75f5` |
| `cpu-quantize-15b-uqff-q8_0.json` | `/data/violet/x39-runs/cpu-quantize-15b-uqff-q8_0.json` | `64ba53ca4be7ae061e2a5c1a8a8f42d4b8ddf3665484b05055bf9a3575f7aa66` |
| `cpu-build-blade-flywheel-v7.json` | `/data/violet/x39-runs/cpu-build-blade-flywheel-v7.json` | `2b9b251c792a1b8ea072de6730f705f363d8ba099a41b1c5e2d3caf1a5ba4bcc` |
| `cpu-score-dev-x39.json` | `/data/violet/x39-runs/cpu-score-dev-x39.json` | `a2d573c3075f2d9687397f3a2d1b2faae9f2685099a41d4bbfbfa6b73fc2518a` |
| `cpu-score-confirm-x39.json` | `/data/violet/x39-runs/cpu-score-confirm-x39.json` | `94fe6c117bdd323a9e1a8edf9cfe558e490f8c79bcd711009ba4f498388ea9c1` |
