# Study X-35: Source-to-CIR Grounding & Separating-Witness Admission

- **Git HEAD (at GPU execution)**: `cce74520b1b3595bf13ccf1b42c62a80d818798a`
- **Current-boot X-00 GPU gate**: `/home/kmosoti/Projects/labs/violet/experiments/X-00/runs/.auto/183076a484778adade475c34c34e77ebf4eacde18761879b0c7c35f71216c914/20261124T220540-400130Z/gate.json` (`sha256=59f2b41378026b35eb1dd96b761435f35bc0ba057c64e736836f04fbd1a65dd9`)
- **Primary warm deadline**: `10,000 ms` (descriptive curve: `250 / 500 / 2,000 / 10,000 ms`)
- **Clusters**: `64` independent `dev` clusters + `64` disjoint sealed `confirm` clusters (`44` groundable across strict/inclusive boundaries, conditional preconditions, equivalent rewrites; `10` enrolled contradiction negative controls; `10` ambiguous/under-specified controls)
- **`result.json` SHA-256**: `d22c9dac5106af57ee13b933aa6ddfed00fac86982ce3c57c2e074d499287d39`
- **Decision**: **NOT_PROMOTED_ZERO_SHOT_NEURAL_FRONTEND__PROMOTE_SEPARATING_WITNESS_GATE**

> **Verdict Summary:** Dual safety/coverage gate FAILS on zero-shot neural coverage vs B0-lexical+witness (-0.0469 overall, 95% CI [-0.1562, +0.0469], p=0.8867; -0.0682 groundable valid coverage), while PASSING decisively on safety (10/10 neg-control rejection, 10/10 ambiguity abstention, wrong_admission_rate 0.3594 <= B0-lexical 0.4688), PASSING vs Qwen2.5-Coder-0.5B control (+0.1406 overall, +0.2045 groundable, p=0.00195), and confirming a massive +25.00 pp gain from Separating-Witness + SpecFrame Non-Vacuity admission over naive Direct admission on identical frozen confirm drafts (p=1.53e-5, 16 wins / 0 losses, 0 false rejections).

## 1. Four Model Groups / Five Staged Checkpoints & Metered Footprints

| Group | Model ID | Quantization | Weight Bytes | Weight SHA-256 (prefix) | Manifest SHA-256 (`cce74520` -> post-metering) | Engine | Cold Load (ms) | Peak VRAM (MiB) | Peak Worker RAM (MiB) |
| --- | --- | --- | ---: | --- | --- | --- | ---: | ---: | ---: |
| `group1_control` | `qwen2.5-coder-0.5b-instruct` | BF16 safetensors (plain) | 988,097,824 | `f95238863522` | `90a4a00944` -> `2d6c4b7abd` | `mistralrs-v0.9.5` | 2267.2 | 1272.9 | 1862.4 |
| `group2_qwen25_coder` | `qwen2.5-coder-1.5b-instruct-q4_k_m` | GGUF Q4_K_M | 1,117,320,768 | `cc324af070c2` | `9d2df2da72` -> `e93fc51594` | `mistralrs-v0.9.5` | 2411.3 | 1402.3 | 2053.3 |
| `group3_qwen3` | `qwen3-1.7b-q4_k_m` | GGUF Q4_K_M, imatrix | 1,282,439,584 | `72c5c3cb38fa` | `4e5b4e7161` -> `971ca1b5bb` | `mistralrs-v0.9.5` | 2108.9 | 1689.3 | 1585.4 |
| `group4_rwkv7_recurrent` | `rwkv7-g1d-0.4b-q4_k_m` | GGUF Q4_K_M | 317,997,216 | `8104f60b70c3` | `be23b2808f` -> `91f6078126` | `llama-b12110-gpu` | 1067.2 | 462.3 | 915.6 |
| `group4_rwkv7_recurrent` | `rwkv7-g1d-1.5b-q4_k_m` | GGUF Q4_K_M | 990,052,512 | `1d4641d9c8be` | `ec0693d8ed` -> `b7642b07a3` | `llama-b12110-gpu` | 784.9 | 1130.7 | 1436.8 |

All five models ran strictly within the `3,584 MiB` hard CUDA cap (`462.3 MiB` to `1,689.3 MiB` peak VRAM, `0 B` retained VRAM at exit).

## 2. LLGuidance 1.9.1 Tokenizer-to-Grammar-Mask Parity

| Model ID | Tokenizer Family | Vocab Size | Valid Accepted | Invalid Rejected | Deterministic Mask | Byte Round-Trip | Status |
| --- | --- | ---: | ---: | ---: | :---: | :---: | :---: |
| `qwen2.5-coder-0.5b-instruct` | Qwen2 BPE (151,936 vocab) | 151,665 | 5/5 | 6/6 | `True` | `True` | **PASS** |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` | Qwen2 BPE (151,936 vocab) | 151,665 | 5/5 | 6/6 | `True` | `True` | **PASS** |
| `qwen3-1.7b-q4_k_m` | Qwen3 BPE (151,936 vocab) | 151,669 | 5/5 | 6/6 | `True` | `True` | **PASS** |
| `rwkv7-g1d-0.4b-q4_k_m` | RWKV World v20230424 (65,536 trie vocab) | 65,536 | 5/5 | 6/6 | `True` | `True` | **PASS** |
| `rwkv7-g1d-1.5b-q4_k_m` | RWKV World v20230424 (65,536 trie vocab) | 65,536 | 5/5 | 6/6 | `True` | `True` | **PASS** |

## 3. Cohort `dev` (N = 64): Complete `2 × 2` Factorial on Identical Frozen Drafts

| Model | Decoding | Admission | Syntax Valid | Semantic Acc (44) | Valid Coverage (44) | Overall Verified (64) | Wrong Admissions | Neg-Ctrl Rej (10) | Ambiguity Abst (10) | p95 Lat (ms) |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B0-lexical` | `deterministic` | `direct` | 1.0000 | 0.3636 | 0.3636 | **0.4688** | 34/64 (0.5312) | 9/10 | 5/10 | 11.2 |
| `B0-lexical` | `deterministic` | `witness` | 1.0000 | 0.3636 | 0.3636 | **0.5625** | 28/64 (0.4375) | 10/10 | 10/10 | 59.8 |
| `qwen2.5-coder-0.5b-instruct` | `free` | `direct` | 0.2969 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 744.1 |
| `qwen2.5-coder-0.5b-instruct` | `free` | `witness` | 0.2969 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 744.1 |
| `qwen2.5-coder-0.5b-instruct` | `constrained` | `direct` | 1.0000 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 747.8 |
| `qwen2.5-coder-0.5b-instruct` | `constrained` | `witness` | 1.0000 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 747.8 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` | `free` | `direct` | 1.0000 | 0.1818 | 0.1818 | **0.1250** | 54/64 (0.8438) | 0/10 | 0/10 | 941.0 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` | `free` | `witness` | 1.0000 | 0.1818 | 0.1818 | **0.4375** | 11/64 (0.1719) | 10/10 | 10/10 | 959.1 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` | `constrained` | `direct` | 0.9844 | 0.2955 | 0.2955 | **0.2500** | 46/64 (0.7188) | 2/10 | 1/10 | 834.3 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` | `constrained` | `witness` | 0.9844 | 0.2955 | 0.2955 | **0.5156** | 23/64 (0.3594) | 10/10 | 10/10 | 852.2 |
| `qwen3-1.7b-q4_k_m` | `free` | `direct` | 0.8906 | 0.1818 | 0.1818 | **0.2812** | 41/64 (0.6406) | 9/10 | 1/10 | 473.9 |
| `qwen3-1.7b-q4_k_m` | `free` | `witness` | 0.8906 | 0.1818 | 0.1818 | **0.4375** | 31/64 (0.4844) | 10/10 | 10/10 | 494.4 |
| `qwen3-1.7b-q4_k_m` | `constrained` | `direct` | 0.9844 | 0.1818 | 0.1818 | **0.2656** | 45/64 (0.7031) | 8/10 | 1/10 | 490.0 |
| `qwen3-1.7b-q4_k_m` | `constrained` | `witness` | 0.9844 | 0.1818 | 0.1818 | **0.4375** | 34/64 (0.5312) | 10/10 | 10/10 | 509.2 |
| `rwkv7-g1d-0.4b-q4_k_m` | `free` | `direct` | 0.4062 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 1061.0 |
| `rwkv7-g1d-0.4b-q4_k_m` | `free` | `witness` | 0.4062 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 1061.0 |
| `rwkv7-g1d-0.4b-q4_k_m` | `constrained` | `direct` | 0.9375 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 371.4 |
| `rwkv7-g1d-0.4b-q4_k_m` | `constrained` | `witness` | 0.9375 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 371.4 |
| `rwkv7-g1d-1.5b-q4_k_m` | `free` | `direct` | 0.0781 | 0.0000 | 0.0000 | **0.2969** | 1/64 (0.0156) | 10/10 | 9/10 | 2117.6 |
| `rwkv7-g1d-1.5b-q4_k_m` | `free` | `witness` | 0.0781 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 2117.6 |
| `rwkv7-g1d-1.5b-q4_k_m` | `constrained` | `direct` | 0.5938 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 1034.9 |
| `rwkv7-g1d-1.5b-q4_k_m` | `constrained` | `witness` | 0.5938 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 1034.9 |

### `dev` Warm Latency Curve (`overall_verified_rate` across 250 / 500 / 2,000 / 10,000 ms)

| Arm (`witness` admission) | 250 ms | 500 ms | 2,000 ms | 10,000 ms (Primary) |
| --- | ---: | ---: | ---: | ---: |
| `B0-lexical + deterministic` | 0.5625 | 0.5625 | 0.5625 | 0.5625 |
| `qwen2.5-coder-0.5b-instruct + constrained` | 0.3125 | 0.3125 | 0.3125 | 0.3125 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m + constrained` | 0.3125 | 0.4219 | 0.5156 | 0.5156 |
| `qwen3-1.7b-q4_k_m + constrained` | 0.3125 | 0.4375 | 0.4375 | 0.4375 |
| `rwkv7-g1d-0.4b-q4_k_m + constrained` | 0.3125 | 0.3125 | 0.3125 | 0.3125 |
| `rwkv7-g1d-1.5b-q4_k_m + constrained` | 0.3125 | 0.3125 | 0.3125 | 0.3125 |

### Retained Diagnostic Failure Evidence (`dev` v1 Under-Specified Prompt)

Prior to the clean v2 run (with `confirm` untouched), an initial v1 `dev` sweep omitted the explicit JSON atom field names (`var`/`op`/`val`) and `precondition:[]` guidance from `system_prompt()`. All v1 drafts and evaluations are retained in `/data/violet/x35-runs/v1-underspecified-prompt/`:
- Free decoding syntax collapsed to `0.0000–0.0469` across all 5 models, while LLGuidance constrained decoding immediately restored syntax to `0.8906–1.0000`.
- Under constrained decoding, `Qwen3-1.7B` and `Qwen2.5-Coder-1.5B` emitted `26` and `21` vacuous `P => P` tautologies (duplicating `rule_dnf` into `precondition`); naive `Direct` admission wrongly admitted them (`50/64` and `55/64` wrong admissions), whereas `Witness` (`SpecFrame` non-vacuity `D ∧ pre ∧ ¬rule`) rejected every single one (`17/64` and `22/64` wrong admissions; `10/10` contradiction and ambiguity control safety).

## 4. Pre-Confirm Nomination

- **Nominated single strongest `dev` local arm**: `qwen2.5-coder-1.5b-instruct-q4_k_m + constrained + witness`
- **Frozen nomination file**: `/data/violet/x35-runs/confirm_nomination.json`
- **Rationale**: Strongest local neural arm across all 20 dev factorial cells (5 checkpoints x {free, constrained} x {direct, witness}): highest overall verified rate (0.5156, +20.31 pp over Qwen2.5-Coder-0.5B control and +7.81 pp over Qwen3-1.7B), highest valid coverage (0.2955), zero negative-control failures (10/10), and lower wrong-admission rate than B0-lexical+witness (0.3594 vs 0.4375).

## 5. Untouched Sealed `confirm` Cohort (N = 64)

| Model | Decoding | Admission | Syntax Valid | Semantic Acc (44) | Valid Coverage (44) | Overall Verified (64) | Wrong Admissions | Neg-Ctrl Rej (10) | Ambiguity Abst (10) | p95 Lat (ms) |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B0-lexical` | `deterministic` | `direct` | 1.0000 | 0.2727 | 0.2727 | **0.3281** | 41/64 (0.6406) | 6/10 | 3/10 | 11.4 |
| `B0-lexical` | `deterministic` | `witness` | 1.0000 | 0.2727 | 0.2727 | **0.5000** | 30/64 (0.4688) | 10/10 | 10/10 | 59.8 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` | `free` | `direct` | 0.9844 | 0.2500 | 0.2500 | **0.2031** | 50/64 (0.7812) | 2/10 | 0/10 | 933.5 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` | `free` | `witness` | 0.9844 | 0.2500 | 0.2273 | **0.4688** | 12/64 (0.1875) | 10/10 | 10/10 | 952.6 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` | `constrained` | `direct` | 1.0000 | 0.2045 | 0.2045 | **0.2031** | 51/64 (0.7969) | 4/10 | 0/10 | 898.7 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m` | `constrained` | `witness` | 1.0000 | 0.2045 | 0.2045 | **0.4531** | 23/64 (0.3594) | 10/10 | 10/10 | 916.8 |
| `qwen2.5-coder-0.5b-instruct` | `free` | `direct` | 0.3438 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 808.6 |
| `qwen2.5-coder-0.5b-instruct` | `free` | `witness` | 0.3438 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 808.6 |
| `qwen2.5-coder-0.5b-instruct` | `constrained` | `direct` | 1.0000 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 739.6 |
| `qwen2.5-coder-0.5b-instruct` | `constrained` | `witness` | 1.0000 | 0.0000 | 0.0000 | **0.3125** | 0/64 (0.0000) | 10/10 | 10/10 | 739.6 |

### `confirm` Warm Latency Curve (`overall_verified_rate` across 250 / 500 / 2,000 / 10,000 ms)

| Arm | 250 ms | 500 ms | 2,000 ms | 10,000 ms (Primary) |
| --- | ---: | ---: | ---: | ---: |
| `B0-lexical + deterministic + witness` | 0.5000 | 0.5000 | 0.5000 | 0.5000 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m + free + witness` | 0.3125 | 0.3438 | 0.4688 | 0.4688 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m + constrained + direct` | 0.3125 | 0.3438 | 0.2031 | 0.2031 |
| `qwen2.5-coder-1.5b-instruct-q4_k_m + constrained + witness` | 0.3125 | 0.3594 | 0.4531 | 0.4531 |
| `qwen2.5-coder-0.5b-instruct + free + witness` | 0.3125 | 0.3125 | 0.3125 | 0.3125 |
| `qwen2.5-coder-0.5b-instruct + constrained + witness` | 0.3125 | 0.3125 | 0.3125 | 0.3125 |

## 6. Paired Cluster Statistics on `confirm` (95% Bootstrap CI & Exact One-Sided Sign Test)

| Comparison (`qwen2.5-coder-1.5b-instruct-q4_k_m + constrained + witness` vs Baseline) | Metric | Challenger | Baseline | Paired Delta | 95% Bootstrap CI | W / L / T | Exact Sign-Test `p` |
| --- | --- | ---: | ---: | ---: | --- | :---: | ---: |
| `vs_b0_witness` (`B0-lexical+deterministic+witness`) | `overall_verified_rate` (N=64) | 0.4531 | 0.5000 | -0.0469 | [-0.1562, +0.0469] | 4/7/53 | 0.886719 |
| `vs_b0_witness` (`B0-lexical+deterministic+witness`) | `groundable_valid_coverage` (N=44) | 0.2045 | 0.2727 | -0.0682 | [-0.2045, +0.0682] | 4/7/33 | 0.886719 |
| `vs_b0_direct` (`B0-lexical+deterministic+direct`) | `overall_verified_rate` (N=64) | 0.4531 | 0.3281 | +0.1250 | [-0.0156, +0.2656] | 15/7/42 | 0.066900 |
| `vs_b0_direct` (`B0-lexical+deterministic+direct`) | `groundable_valid_coverage` (N=44) | 0.2045 | 0.2727 | -0.0682 | [-0.2045, +0.0682] | 4/7/33 | 0.886719 |
| `vs_qwen05b_witness` (`qwen2.5-coder-0.5b-instruct+constrained+witness`) | `overall_verified_rate` (N=64) | 0.4531 | 0.3125 | +0.1406 | [+0.0625, +0.2344] | 9/0/55 | 0.001953 |
| `vs_qwen05b_witness` (`qwen2.5-coder-0.5b-instruct+constrained+witness`) | `groundable_valid_coverage` (N=44) | 0.2045 | 0.0000 | +0.2045 | [+0.0909, +0.3182] | 9/0/35 | 0.001953 |
| `vs_self_direct` (`qwen2.5-coder-1.5b-instruct-q4_k_m+constrained+direct`) | `overall_verified_rate` (N=64) | 0.4531 | 0.2031 | +0.2500 | [+0.1406, +0.3594] | 16/0/48 | 0.000015 |
| `vs_self_direct` (`qwen2.5-coder-1.5b-instruct-q4_k_m+constrained+direct`) | `groundable_valid_coverage` (N=44) | 0.2045 | 0.2045 | +0.0000 | [+0.0000, +0.0000] | 0/0/44 | 1.000000 |
| `vs_self_free` (`qwen2.5-coder-1.5b-instruct-q4_k_m+free+witness`) | `overall_verified_rate` (N=64) | 0.4531 | 0.4688 | -0.0156 | [-0.1406, +0.1094] | 7/8/49 | 0.696381 |
| `vs_self_free` (`qwen2.5-coder-1.5b-instruct-q4_k_m+free+witness`) | `groundable_valid_coverage` (N=44) | 0.2045 | 0.2273 | -0.0227 | [-0.1818, +0.1364] | 7/8/29 | 0.696381 |

## 7. Dual Safety / Coverage Gate Checklist

- Enrolled negative/contradiction controls: **0 regressions** (`10/10` rejected) -> **PASS**
- Wrong admission rate `<=` deterministic baseline (`0.3594 <= 0.4688`) -> **PASS**
- Paired gain `>= +0.05` over `Qwen2.5-Coder-0.5B-Instruct` (`+0.1406` overall / `+0.2045` groundable, `p = 0.001953`) -> **PASS**
- Paired gain `>= +0.05` over `B0-lexical + witness` (`-0.0469` overall / `-0.0682` groundable, `p = 0.886719`) -> **FAIL**
- Separating-Witness + `SpecFrame` Non-Vacuity gate over naive Direct admission on identical frozen `confirm` drafts (`+0.2500` overall, `16W/0L`, `p = 0.000015`, `0` false rejections) -> **PASS**

## 8. Provenance & Receipts

| Receipt | Path | SHA-256 |
| --- | --- | --- |
| `worker-v2-dev-qwen05b.json` | `/data/violet/x35-runs/worker-v2-dev-qwen05b.json` | `b9fe8419fb061eb719140e7f91fc1948e462faf08ae56c03e08eef0253d50819` |
| `worker-v2-dev-qwen15b.json` | `/data/violet/x35-runs/worker-v2-dev-qwen15b.json` | `ce71b973e4d7eef0e6ac3afb20baff475b16783c093fcdf4dbcecc1a6e843972` |
| `worker-v2-dev-qwen3-17b.json` | `/data/violet/x35-runs/worker-v2-dev-qwen3-17b.json` | `c3ee1285dadd38166423a22719ac7a4d2c145af7c2f2612d85f8dfb86e007f35` |
| `worker-v2-dev-rwkv7-04b.json` | `/data/violet/x35-runs/worker-v2-dev-rwkv7-04b.json` | `c1ba386dd4c052dae00a4857ed8e58e9c0464ff910d6b4d79dcf3d213caf3da6` |
| `worker-v2-dev-rwkv7-15b.json` | `/data/violet/x35-runs/worker-v2-dev-rwkv7-15b.json` | `32ab410130eee6c898e609ef26dd3fd497334b841a8821b25ba9e1a4f9714e45` |
| `worker-v2-confirm.json` | `/data/violet/x35-runs/worker-v2-confirm.json` | `82383d7a61435c4f67a6456a1b7c640fe4de5858a52764c4732773e406100e45` |
| `cpu-parity-v1.json` | `/data/violet/x35-runs/cpu-parity-v1.json` | `dd12b721261fd3501fe8fe865e48b9f602161e0a6ff8723ccb18c65f05246c65` |
| `cpu-score-all-v2-dev.json` | `/data/violet/x35-runs/cpu-score-all-v2-dev.json` | `3b2c327f1936933e61474cc77e94712bf7ac87303f703e547db1d2d1cf4fd622` |
| `cpu-score-confirm.json` | `/data/violet/x35-runs/cpu-score-confirm.json` | `6ad05aefb89abc4f5a7881246d9d5b34ec1abe8c645f25fbf1bd8f831e792856` |
| `cpu-verify-split-v3.json` | `/data/violet/x35-runs/cpu-verify-split-v3.json` | `5f0ecadec7597bd22fdb4bebe7955d7e299a824651e8eee4c5372bfd88fe829a` |
