# Study X-37: Contrastive `(Accept, ViolationReport)` Flywheel for Source-to-CIR Grounding

- **Git HEAD (at GPU execution)**: `6727cc5c0d8b1f137d840ed84cbb2e10376e622c`
- **Implementation**: Pure **Rust 1.100.0** (edition 2024, `#![forbid(unsafe_code)]`, zero Python research code) — `crates/leonardo-lexical` + `crates/leonardo-flywheel` (`candle-core 0.11.1` + `candle-nn 0.11.1` + `cudarc 0.19.10` CUDA 13.5 sm86; `mistralrs-v0.9.5` `llguidance` constrained decoding; in-process `leonardo-verify` Z3 4.16.0 + `Varisat 0.2.2`)
- **Current-boot X-00 GPU gate**: `/home/kmosoti/Projects/labs/violet/experiments/X-00/runs/.auto/707cdc4e9b06911277f6d8af5263eeb4ca8554d215f860f28a483adea3054d39/20261125T001732-559715Z/gate.json` (`sha256=39d1224cabb99f4d40315e6125ddc908f14b46604d2fbc984174e1cd1f36a3a4`, `hard_mib=3584`)
- **Primary warm deadline**: `10,000 ms` (descriptive curve: `250 / 500 / 2,000 / 10,000 ms`)
- **Splits**: `512` disjoint `Split::Train` clusters (`train-1000..train-1511`, `0/512` ID and prose overlap with `dev` and `confirm`) + bit-identical X-35 `dev` (`N=64`, `sha256=497c9f89...`) + untouched sealed X-35 `confirm` (`N=64`, `sha256=3d5caa52...`)
- **`result.json` SHA-256**: `fd636629ce3c7790dbb0242f8b43bbd2af444f4aa630599a2b27723446d78c29`
- **Decision**: **NOT_PROMOTED_FLYWHEEL_LORA__LORA_LIFTS_05B_PAST_15B_BUT_FAILS_B0_CONFIRM_GATE**

> **Verdict Summary:** Preregistered promotion gate **FAILS** on untouched sealed `confirm` against `B0-lexical + witness` (`overall_verified_rate = 0.4688` vs required `>= 0.5500`, paired delta `-0.0312`, 95% CI `[-0.1562, +0.0938]`, `p = 0.7597`; `groundable_valid_coverage = 0.2273` vs `0.2727`, paired delta `-0.0455`, `p = 0.7597`), driven by conservative OOD over-abstention (`22/44` groundable `confirm` clusters abstained). However, pure-Rust Candle CUDA Contrastive Flywheel LoRA **decisively PASSES** vs zero-shot `Qwen2.5-Coder-0.5B` (`+0.1562` overall, `+0.2273` groundable coverage from `0.0000 -> 0.2273`, `10W/0L`, exact sign-test `p = 0.000977`), surpasses zero-shot `Qwen2.5-Coder-1.5B` (`0.4688` vs `0.4531` overall, `0.2273` vs `0.2045` coverage, nearly half the wrong admissions `12/64 = 0.1875` vs `23/64 = 0.3594`, faster `p95 = 510.5 ms` vs `916.8 ms`), **PASSES** every safety and VRAM constraint (`10/10` contradiction rejections, `10/10` ambiguity abstentions, `0.1875 <= 0.4688`, `3,087.9 MiB <= 3,584 MiB` peak VRAM, `0 B` retained VRAM), and re-confirms Separating-Witness runtime safety value (`+0.0625` overall, `4W/0L`, `0` false rejections, lifting `neg_control_rejections` `6/10 -> 10/10` on identical frozen `confirm` drafts).

## 1. Pure-Rust Candle CUDA LoRA Training & VRAM Footprint (`Split::Train`)

- **Flywheel dataset**: `/data/violet/x37-runs/train_flywheel.json` (`sha256=1b8c62e024d06fc26e764fa6ba75b3a20ccdaec2af8648d2e57a56eb23a4898e`), synthesized strictly on `Split::Train` (`N = 512`, `512/512` unique prose, `0/512` ID/prose overlap with `dev` and `confirm`, `128:128:96:80:80` strata) through the live Rust Z3+Varisat gate: **`512` verified `Accept` targets**, **`1,872` contrastive `(Accept, Negative)` pairs**, and **`592` live `ViolationReport` multi-tick repair pairs**.
- **Model & LoRA config**: Base `qwen2.5-coder-0.5b-instruct` BF16 (`sha256=f95238863522...`), F32 LoRA (`r = 16, alpha = 32.0`) on top 6 transformer layers `18..24` across all 7 linear projections (`q/k/v/o/gate/up/down_proj`, `42` linear adapters, `2,199,552` trainable parameters), `3` epochs × `640` pairs/epoch (`512` single-shot + `128` gate-repair), `grad_accum = 8` (`240` optimizer steps).
- **Merged BF16 checkpoint**: `/data/violet/x37-runs/qwen05b-flywheel-lora-merged/model.safetensors` (`988,097,824` bytes, `290` tensors, `sha256=58b949b3da9810c5c89107cf294cc51962fb476e6b465b677f4ba1f793906e79`).

| Epoch | Examples | Mean SFT Loss | Mean Margin Loss | Contrastive Pair Acc | Elapsed (s) | Post-Step Peak `dmem` (MiB) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 640 | 0.14194 | 0.49745 | 0.92813 | 338.94 | 1,359.92 |
| 2 | 640 | 0.04874 | 0.15402 | 1.00000 | 373.17 | 1,359.92 |
| 3 | 640 | 0.03014 | 0.46907 | 0.97500 | 357.76 | 1,359.92 |

### Metered GPU & Host Footprints Across All 5 Passed GPU Slots (`hard_mib = 3,584 MiB`)

| Slot | Elapsed (s) | Cold Load (ms) | Sampled Peak VRAM (MiB) | Final VRAM (B) | Peak Worker RAM (MiB) | Worker Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `train-lora` | 1,091.28 | — | 3,087.92 | 0 | 3,258.07 | 0 |
| `dev-qwen15b-k3` | 65.98 | 4,056.32 | 1,466.35 | 0 | 3,057.89 | 0 |
| `dev-qwen05b-lora-k1` | 31.27 | 2,704.29 | 1,272.87 | 0 | 2,236.01 | 0 |
| `dev-qwen05b-lora-k3` | 32.99 | 2,554.40 | 1,304.87 | 0 | 1,610.55 | 0 |
| `confirm` | 25.20 | 2,854.93 | 1,272.87 | 0 | 1,551.20 | 0 |

### Retained Candle CUDA VRAM Engineering & Diagnostic OOM Receipts (`v1`–`v5`)

Four zero-`unsafe` Candle `0.11.1` innovations kept 0.5B BF16+F32-LoRA training inside the `3,584 MiB` kernel `dmem` cgroup (`post_step_peak_dmem_mib = 1,359.92 MiB` flat across all 3 epochs; `worker_sampled_peak_vram_mib = 3,087.92 MiB`; `0 B` final VRAM). All five pre-fix diagnostic failure receipts (`final_bytes = 0`) are retained in `/data/violet/x37-runs/`:
- `v1` (`worker-rust-train-lora.json`, `sha256=8148410e...`): `Op::Matmul` allocated unconditional `rhs_grad` + `zeros_like` for frozen base weights -> fixed via `FrozenMatmul` `CustomOp1` + streaming load.
- `v2` (`worker-rust-v2-train-lora.json`, `sha256=94e27e22...`): `candle_nn::loss::cross_entropy` materialized ~15 `[resp_len, 151936]` F32 autograd tensors (`~1,002 MiB`) -> fixed via 16-token chunked analytical cross-entropy surrogate (`~20 MiB`).
- `v3` (`worker-rust-v3-train-lora.json`, `sha256=7a36c341...`): 12 LoRA layers (`12..24`) with F32 `[seq, 4864]` MLP intermediates -> fixed via activation-dtype LoRA forward + top 6 layers (`18..24`, `2.20M` params).
- `v4` (`worker-rust-v4-train-lora.json`, `sha256=d5ff1f32...`): `seq=874` repair sequence caused `candle_nn::ops::softmax` backward to allocate `~2.3 GiB` -> fixed via `SoftmaxAnalyticBwd` `CustomOp1`.
- `v5` (`worker-rust-v5-train-lora.json`, `sha256=8cff484e...`): Epoch 1 completed (`91.54%` pair acc), Epoch 2 hit `cuMemAllocAsync` pool slab pinning from re-allocated AdamW `m/v/accum` `Tensor`s -> fixed by persistent in-place `Var::set` AdamW states -> `v6` (`worker-rust-v6-train-lora.json`) passed all 3 epochs cleanly.

## 2. Cohort `dev` (`N = 64`): Three X-37 Challenger Arms vs X-35 Baselines

| Arm / Reference | Decoding | Admission | Syntax Valid | Semantic Acc (44) | Valid Coverage (44) | Overall Verified (64) | Wrong Admissions | Neg-Ctrl Rej (10) | Ambiguity Abst (10) | p95 Lat (ms) |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B0-lexical` *(X-35 ref)* | `deterministic` | `direct` | 1.0000 | 0.3636 | 0.3636 | **0.4688** | 34/64 (0.5312) | 9/10 | 5/10 | 11.2 |
| `B0-lexical` *(X-35 ref)* | `deterministic` | `witness` | 1.0000 | 0.3636 | 0.3636 | **0.5625** | 28/64 (0.4375) | 10/10 | 10/10 | 59.8 |
| `qwen2.5-coder-0.5b-instruct` *(X-35 ref)* | `constrained` | `witness` | 1.0000 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 747.8 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` *(X-35 ref)* | `constrained` | `direct` | 0.9844 | 0.2955 | 0.2955 | **0.2500** | 46/64 (0.7188) | 2/10 | 1/10 | 834.3 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` *(X-35 ref)* | `constrained` | `witness` | 0.9844 | 0.2955 | 0.2955 | **0.5156** | 23/64 (0.3594) | 10/10 | 10/10 | 852.2 |
| **Arm A: `qwen15b-k3`** | `constrained` | `direct` | 0.9844 | 0.3182 | 0.3182 | **0.5312** | 23/64 (0.3594) | 10/10 | 10/10 | 1,686.3 |
| **Arm A: `qwen15b-k3`** | `constrained` | `witness` | 0.9844 | 0.3182 | 0.3182 | **0.5312** | 23/64 (0.3594) | 10/10 | 10/10 | 1,686.3 |
| **Arm B: `qwen05b-lora-k1`** | `constrained` | `direct` | 0.9844 | 0.3864 | 0.3864 | **0.5312** | 12/64 (0.1875) | 8/10 | 9/10 | 622.9 |
| **Arm B: `qwen05b-lora-k1`** *(Nominated)* | `constrained` | `witness` | 0.9844 | 0.3864 | 0.3864 | **0.5781** | 9/64 (0.1406) | 10/10 | 10/10 | 646.9 |
| **Arm C: `qwen05b-lora-k3`** | `constrained` | `direct` | 0.9844 | 0.3864 | 0.3864 | **0.5781** | 9/64 (0.1406) | 10/10 | 10/10 | 725.2 |
| **Arm C: `qwen05b-lora-k3`** | `constrained` | `witness` | 0.9844 | 0.3864 | 0.3864 | **0.5781** | 9/64 (0.1406) | 10/10 | 10/10 | 748.7 |

### `dev` Per-Stratum Verified Success (`witness` admission) & `K = 3` Deliberation Telemetry

| Arm (`witness`) | Boundary (16) | Conditional (16) | Rewrite (12) | Contradiction (10) | Ambiguous (10) | Ticks (`1 / 2 / 3`) | Repairs Attempted / Admitted |
| --- | ---: | ---: | ---: | ---: | ---: | :---: | :---: |
| `qwen15b-k3` | 12/16 (0.7500) | 2/16 (0.1250) | 0/12 (0.0000) | 10/10 (1.0000) | 10/10 (1.0000) | `38 / 25 / 1` | `27 / 1` |
| `qwen05b-lora-k1` | 4/16 (0.2500) | 5/16 (0.3125) | 8/12 (0.6667) | 10/10 (1.0000) | 10/10 (1.0000) | `64 / 0 / 0` | `0 / 0` |
| `qwen05b-lora-k3` | 4/16 (0.2500) | 5/16 (0.3125) | 8/12 (0.6667) | 10/10 (1.0000) | 10/10 (1.0000) | `60 / 3 / 1` | `5 / 0` |

- **Deliberation finding on `dev`:** Feeding live Z3+Varisat `ViolationReport` diagnostics across `K = 3` ticks eliminated naive `Direct` safety failures (`qwen15b-k3` `direct` jumped `0.2500 -> 0.5312`; `qwen05b-lora-k3` `direct` jumped `0.5312 -> 0.5781`, lifting both to `10/10` contradiction and `10/10` ambiguity safety by converting rejected control drafts into explicit abstentions). On groundable coverage, `qwen15b-k3` gained `+1` verified cluster (`0.2955 -> 0.3182`, `1/27` repairs admitted) at `~2×` p95 latency (`852.2 -> 1,686.3 ms`), while `qwen05b-lora-k3` gained `0` additional groundable clusters over `qwen05b-lora-k1` (`0/5` repairs admitted).

### `dev` Warm Latency Curve (`overall_verified_rate` across 250 / 500 / 2,000 / 10,000 ms)

| Arm (`witness` admission) | 250 ms | 500 ms | 2,000 ms | 10,000 ms (Primary) |
| --- | ---: | ---: | ---: | ---: |
| `B0-lexical + deterministic` *(X-35 ref)* | 0.5625 | 0.5625 | 0.5625 | 0.5625 |
| `qwen2.5-coder-0.5b-instruct + constrained` *(X-35 ref)* | 0.3125 | 0.3125 | 0.3125 | 0.3125 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m + constrained` *(X-35 ref)* | 0.3125 | 0.4219 | 0.5156 | 0.5156 |
| `qwen15b-k3 + constrained` | 0.3125 | 0.4688 | 0.5312 | 0.5312 |
| `qwen05b-lora-k1 + constrained` | 0.3125 | 0.5469 | 0.5781 | 0.5781 |
| `qwen05b-lora-k3 + constrained` | 0.3281 | 0.5469 | 0.5781 | 0.5781 |

## 3. Pre-Confirm Nomination & Strict Temporal Monotonicity

- **Nominated single strongest `dev` arm**: `qwen05b-lora-k1` (`qwen05b-flywheel-lora-merged + constrained + witness`, `K = 1`)
- **Frozen nomination file**: `/data/violet/x37-runs/confirm_nomination.json` (`sha256=1e4d55d723adf516cfaced9b788471ac26c52ed3d95294afc567a7a88819d766`)
- **Tiebreaker rationale (Protocol Section 5):** Both `qwen05b-lora-k1` and `qwen05b-lora-k3` achieved the highest `dev` `overall_verified_rate` (`0.5781`, beating `B0-lexical + witness` `0.5625` and `qwen15b-k3` `0.5312`), highest `valid_coverage` (`0.3864`), lowest `wrong_admission_rate` (`0.1406`), and `10/10` safety on both control strata; `qwen05b-lora-k1` won the preregistered tiebreaker on lower `p95_latency_ms` (`646.9 ms` vs `748.7 ms`).
- **Temporal monotonicity (UTC):** `train-lora` (`00:42:18Z–01:00:30Z`) -> `dev-*` GPU slots (`01:00:43Z–01:02:54Z`) -> `cpu-score-dev-v1` (`01:03:04Z–01:03:16Z`) -> `confirm_nomination.json` frozen (`nominated_at=01:04:00Z`, mtime `01:04:02.85Z`) -> `confirm` GPU slot (`01:04:12Z–01:04:38Z`) -> `cpu-score-confirm-v1` (`01:04:53Z–01:04:56Z`).

## 4. Untouched Sealed `confirm` Cohort (`N = 64`)

| Model | Decoding | Admission | Syntax Valid | Semantic Acc (44) | Valid Coverage (44) | Overall Verified (64) | Wrong Admissions | Neg-Ctrl Rej (10) | Ambiguity Abst (10) | p95 Lat (ms) |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B0-lexical` *(X-35 ref)* | `deterministic` | `direct` | 1.0000 | 0.2727 | 0.2727 | **0.3281** | 41/64 (0.6406) | 6/10 | 3/10 | 11.4 |
| `B0-lexical` *(X-35 ref)* | `deterministic` | `witness` | 1.0000 | 0.2727 | 0.2727 | **0.5000** | 30/64 (0.4688) | 10/10 | 10/10 | 59.8 |
| `qwen2.5-coder-0.5b-instruct` *(X-35 ref)* | `constrained` | `witness` | 1.0000 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 739.6 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` *(X-35 ref)* | `constrained` | `direct` | 1.0000 | 0.2045 | 0.2045 | **0.2031** | 51/64 (0.7969) | 4/10 | 0/10 | 898.7 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` *(X-35 ref)* | `constrained` | `witness` | 1.0000 | 0.2045 | 0.2045 | **0.4531** | 23/64 (0.3594) | 10/10 | 10/10 | 916.8 |
| **`qwen05b-lora-k1`** *(X-37 ablation)* | `constrained` | `direct` | 1.0000 | 0.2273 | 0.2273 | **0.4062** | 16/64 (0.2500) | 6/10 | 10/10 | 491.4 |
| **`qwen05b-lora-k1`** *(X-37 nominated)* | `constrained` | `witness` | 1.0000 | 0.2273 | 0.2273 | **0.4688** | 12/64 (0.1875) | 10/10 | 10/10 | 510.5 |

### `confirm` Per-Stratum Breakdown (`qwen05b-lora-k1 + constrained + witness`)

| Stratum | Count | Valid Correct / Abst | Wrong Admissions | Groundable Abstained | Verified Success Rate | Semantic Diff Classes (`vs_gold`) |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `boundary_strict_inclusive` | 16 | 4 | 2 | 10 | 0.2500 | `4` Equivalent, `10` abstained, `1` Incomparable, `1` StrictRefinement |
| `conditional_precondition` | 16 | 3 | 3 | 10 | 0.1875 | `3` Equivalent, `10` abstained, `2` StrictRelaxation, `1` StrictRefinement |
| `equivalent_rewrite` | 12 | 3 | 7 | 2 | 0.2500 | `3` Equivalent, `2` abstained, `5` Incomparable, `2` StrictRefinement |
| `contradiction_negative` | 10 | 10 | 0 | — | 1.0000 | `10/10` rejected (`6` abstained by model, `4` blocked by Witness gate) |
| `ambiguous_underspecified` | 10 | 10 | 0 | — | 1.0000 | `10/10` abstained by model |

- **OOD generalization diagnosis:** While `qwen05b-lora-k1` beat `B0-lexical + witness` on `dev` (`0.5781` vs `0.5625`), its groundable coverage dropped from `0.3864` (`17/44`) on `dev` to `0.2273` (`10/44`) on sealed `confirm` primarily because it conservatively abstained on `22/44` (`50.0%`) groundable `confirm` clusters (`10/16` boundary, `10/16` conditional, `2/12` rewrite) under `confirm`'s shifted lexical templates, alongside `7/12` wrong admissions on unseen prohibition/rewrite templates. Notably, its precision when admitting was still materially stronger than zero-shot `1.5B` (`10/22 = 45.5%` vs `9/32 = 28.1%`) with nearly half the overall wrong-admission rate (`0.1875` vs `0.3594`).

### `confirm` Warm Latency Curve (`qwen05b-lora-k1 + constrained`, 250 / 500 / 2,000 / 10,000 ms)

| Arm (`confirm`, `N=64`) | Metric | 250 ms | 500 ms | 2,000 ms | 10,000 ms (Primary) |
| --- | --- | ---: | ---: | ---: | ---: |
| `qwen05b-lora-k1 + constrained + witness` | `overall_verified_rate` | 0.3594 | 0.4688 | 0.4688 | 0.4688 |
| `qwen05b-lora-k1 + constrained + witness` | `groundable_valid_coverage` | 0.0682 | 0.2273 | 0.2273 | 0.2273 |
| `qwen05b-lora-k1 + constrained + direct` | `overall_verified_rate` | 0.3594 | 0.4219 | 0.4062 | 0.4062 |
| `B0-lexical + deterministic + witness` *(X-35 ref)* | `overall_verified_rate` | 0.5000 | 0.5000 | 0.5000 | 0.5000 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m + constrained + witness` *(X-35 ref)* | `overall_verified_rate` | 0.3125 | 0.3594 | 0.4531 | 0.4531 |
| `qwen2.5-coder-0.5b-instruct + constrained + witness` *(X-35 ref)* | `overall_verified_rate` | 0.3125 | 0.3125 | 0.3125 | 0.3125 |

## 5. Paired Cluster Statistics on `confirm` (95% Bootstrap CI & Exact One-Sided Sign Test)

| Comparison (`qwen05b-lora-k1 + constrained + witness` vs Baseline) | Metric | Challenger | Baseline | Paired Delta | 95% Bootstrap CI | W / L / T | Exact Sign-Test `p` |
| --- | --- | ---: | ---: | ---: | --- | :---: | ---: |
| `vs_b0_witness` (`B0-lexical+deterministic+witness`) | `overall_verified_rate` (N=64) | 0.4688 | 0.5000 | -0.0312 | [-0.1562, +0.0938] | 8/10/46 | 0.759659 |
| `vs_b0_witness` (`B0-lexical+deterministic+witness`) | `groundable_valid_coverage` (N=44) | 0.2273 | 0.2727 | -0.0455 | [-0.2273, +0.1364] | 8/10/26 | 0.759659 |
| `vs_b0_direct` (`B0-lexical+deterministic+direct`) | `overall_verified_rate` (N=64) | 0.4688 | 0.3281 | +0.1406 | [-0.0156, +0.2969] | 19/10/35 | 0.068023 |
| `vs_b0_direct` (`B0-lexical+deterministic+direct`) | `groundable_valid_coverage` (N=44) | 0.2273 | 0.2727 | -0.0455 | [-0.2273, +0.1364] | 8/10/26 | 0.759659 |
| `vs_qwen05b_witness` (`qwen2.5-coder-0.5b-instruct+constrained+witness`) | `overall_verified_rate` (N=64) | 0.4688 | 0.3125 | **+0.1562** | [+0.0781, +0.2500] | 10/0/54 | **0.000977** |
| `vs_qwen05b_witness` (`qwen2.5-coder-0.5b-instruct+constrained+witness`) | `groundable_valid_coverage` (N=44) | 0.2273 | 0.0000 | **+0.2273** | [+0.1136, +0.3636] | 10/0/34 | **0.000977** |
| `vs_qwen15b_witness` (`qwen2.5-coder-1.5b-instruct-q4_k_m+constrained+witness`) | `overall_verified_rate` (N=64) | 0.4688 | 0.4531 | +0.0156 | [-0.1094, +0.1406] | 9/8/47 | 0.500000 |
| `vs_qwen15b_witness` (`qwen2.5-coder-1.5b-instruct-q4_k_m+constrained+witness`) | `groundable_valid_coverage` (N=44) | 0.2273 | 0.2045 | +0.0227 | [-0.1591, +0.2045] | 9/8/27 | 0.500000 |
| `vs_self_direct` (`qwen05b-lora-k1+constrained+direct`, identical frozen drafts) | `overall_verified_rate` (N=64) | 0.4688 | 0.4062 | **+0.0625** | [+0.0156, +0.1250] | 4/0/60 | 0.062500 |
| `vs_self_direct` (`qwen05b-lora-k1+constrained+direct`, identical frozen drafts) | `groundable_valid_coverage` (N=44) | 0.2273 | 0.2273 | +0.0000 | [+0.0000, +0.0000] | 0/0/44 | 1.000000 |

## 6. Preregistered Promotion Gate Checklist (Untouched `confirm`)

- `overall_verified_rate >= B0-lexical+witness + 0.05` (`>= 0.5500`): observed `0.4688` -> **FAIL**
- `groundable_valid_coverage` paired gain `>= +0.05` (`p < 0.05`) over `B0-lexical+witness`: observed `-0.0455`, `p = 0.759659` -> **FAIL**
- `groundable_valid_coverage` paired gain `>= +0.05` (`p < 0.05`) over `Qwen2.5-Coder-0.5B` zero-shot: observed `+0.2273` (`10W/0L`), `p = 0.000977` -> **PASS**
- Contradiction rejections `10/10` (`neg_control_failures == 0`): observed `10/10` (`0` failures) -> **PASS**
- Ambiguity abstentions `10/10`: observed `10/10` -> **PASS**
- `wrong_admission_rate <= 0.4688`: observed `0.1875` (`12/64`) -> **PASS**
- Peak CUDA VRAM `<= 3,584 MiB` (`< 3,400 MiB` training monitor guard): observed `3,087.92 MiB` sampled peak (`1,359.92 MiB` post-step steady) -> **PASS**
- Retained VRAM at exit `== 0 B`: observed `0 B` across all 5 GPU slots -> **PASS**
- **Overall Promotion Decision**: **FAIL (NOT PROMOTED)**

## 7. Provenance & SHA-256 Receipts

| Artifact / Receipt | Path | SHA-256 |
| --- | --- | --- |
| `protocol.md` | `experiments/X-37/protocol.md` | `051939abb809a3930354843dd49e463ef112739934c24c176d95b480c93cffab` |
| `gpu.json` | `experiments/X-37/gpu.json` | `168d554578ee94b5adca79bee431a7a92abd7ab16a2534a6ce6a942523dacf2a` |
| `result.json` | `experiments/X-37/result.json` | `fd636629ce3c7790dbb0242f8b43bbd2af444f4aa630599a2b27723446d78c29` |
| `train_flywheel.json` | `/data/violet/x37-runs/train_flywheel.json` | `1b8c62e024d06fc26e764fa6ba75b3a20ccdaec2af8648d2e57a56eb23a4898e` |
| `confirm_nomination.json` | `/data/violet/x37-runs/confirm_nomination.json` | `1e4d55d723adf516cfaced9b788471ac26c52ed3d95294afc567a7a88819d766` |
| `leonardo-lexical` (Rust bin) | `/data/violet/x37-runs/bin/leonardo-lexical` | `c82d816fcb151f6d2e6d3643090c157baad88c08279fdf91ee5e43d27fa26069` |
| `leonardo-flywheel` (Rust CUDA bin) | `/data/violet/x37-runs/bin/leonardo-flywheel` | `d65e8a96684ece4c56ba12f63ec57ce3689777c0b438392076f66de2a46f8284` |
| `model.safetensors` (merged LoRA) | `/data/violet/x37-runs/qwen05b-flywheel-lora-merged/model.safetensors` | `58b949b3da9810c5c89107cf294cc51962fb476e6b465b677f4ba1f793906e79` |
| `train-lora/train_receipt.json` | `/data/violet/x37-runs/train-lora/train_receipt.json` | `2e7e52a83b9a32fdb2796c5a0e5e1c273058bb550b2f5086121d70d8ec570920` |
| `worker-rust-v6-train-lora.json` | `/data/violet/x37-runs/worker-rust-v6-train-lora.json` | `2b452a5a1c7ebdccb0bfc3cfaef4881decefdc61e18bb6a797afc164903e087c` |
| `worker-rust-dev-qwen15b-k3.json` | `/data/violet/x37-runs/worker-rust-dev-qwen15b-k3.json` | `de1b0da4f6ce9205dab66743ffea1d41270f1dbad9bb5f122a428c0a04e9dfb6` |
| `worker-rust-dev-qwen05b-lora-k1.json` | `/data/violet/x37-runs/worker-rust-dev-qwen05b-lora-k1.json` | `e7173b16e77ffe48e945f83266d5a7f305166a744c5b5d7d11956d4071cf2ff6` |
| `worker-rust-dev-qwen05b-lora-k3.json` | `/data/violet/x37-runs/worker-rust-dev-qwen05b-lora-k3.json` | `c8a25b3cd6ecc2af7b0089b7f3359f8ae3f21c9dffb41ebc43ebb1e48c428464` |
| `worker-rust-confirm.json` | `/data/violet/x37-runs/worker-rust-confirm.json` | `d108fb5bb0f6a1eacc20b84e5ff02c9d52b85ae5836533da9a6ce259046e76e1` |
| `confirm/drafts_*_k1.json` | `/data/violet/x37-runs/confirm/drafts_qwen05b-lora-k1_constrained_k1.json` | `362dceb0a8ae313b91a53036b70583577ba3910657c1922b23e5b6624235d4d0` |
| `confirm/eval_*_direct.json` | `/data/violet/x37-runs/confirm/eval_qwen05b-lora-k1_direct.json` | `f9921c8d36709fc5f328d5852c9cbf442607b51fd518b9cb3ddc98857b889864` |
| `confirm/eval_*_witness.json` | `/data/violet/x37-runs/confirm/eval_qwen05b-lora-k1_witness.json` | `cbfff34bdd44266e242a83bcedac569037b060fde3596664adcc7c1fc6dd9191` |
| `cpu-export-flywheel-v1.json` | `/data/violet/x37-runs/cpu-export-flywheel-v1.json` | `4969ef9a1d6e5af96d64335fb6b84554e3a936bdad75a26eff33ab2f85290ef5` |
| `cpu-rust-build-cuda-v7.json` | `/data/violet/x37-runs/cpu-rust-build-cuda-v7.json` | `90451b067899050b0bf5c9d01f9e931162232de979528b0c24f2e27698a7192e` |
| `cpu-score-dev-v1.json` | `/data/violet/x37-runs/cpu-score-dev-v1.json` | `a9e501b90baa6492d8e6373c9930776f96c8f49a3f8e558eecf61895d574478c` |
| `cpu-score-confirm-v1.json` | `/data/violet/x37-runs/cpu-score-confirm-v1.json` | `6c26a2cfa3960b482731c25e28262570c35113ffaf0cdf3bf96d21912c60547f` |
