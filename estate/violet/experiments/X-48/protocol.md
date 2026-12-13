# Study X-48 Protocol: Capstone External & Stateful Generalization (`ARC-AGI-1/2`, Text-Only `HLE`, and Held-Out Multi-Turn Stateful Benchmarks)

**State:** `waiting` (prerequisites: `["X-50", "X-49"]`; Stage 3 capstone of the revamped `X-50 -> X-49 -> X-48` sequence)  
**Scope:** Independent offline local evaluation (`0.00 CU`) on `fedora-blade` (`RTX 3060`) and `g15-01` (`RTX 3050 Ti`, public-only) of the **promoted post-`X-50` Stateful JEPA Brain + Library Translator** (and **post-`X-49` `Q-B.A.R.B.` MPS arm**, if promoted out of `X-49`; if `X-49` closes `not_promoted`, `X-48` proceeds immediately with the `X-50` winner). All external benchmarks are already staged at `0.00 CU` under `/data/violet/x48-staging/` with verified `0700` candidate/grader physical separation (`overlap_audit == 0`). Never touch, read, or mix `aporia/evaluation/*` or private holdouts.

---

## 1. Verified Benchmark Staging, Custody & Zero-Overlap Provenance

Per [Study X-46b Result](../X-46b/result.md) (`custodian_overlap_attestation.json`), all candidate and `0700` grader partitions are staged on local disk with `overlap_audit == 0` and `hle_5gram_substantive_leakage == 0` against `kmosoti/barb-experiences` (`24,977` train rows):

| Benchmark | Source & Commit | Staged Candidate Path | Staged Grader Path (`0700`) | Verified Scope Partition |
| --- | --- | --- | --- | --- |
| **ARC-AGI-2** | `https://github.com/ARCPrize/ARC-AGI-2` (`f3283f727488ad98fe575ea6a5ac981e4a188e49`) | `/data/violet/x48-staging/arc/candidate/arc_agi_2/` | `/data/violet/x48-staging/arc/grader/arc_agi_2/` | `1,000` train (`1,076` test items) + `120` public eval (`167` test items: **`116` X-29 clean**, **`4` X-29 exposed** separated) |
| **ARC-AGI-1** | `https://github.com/fchollet/ARC-AGI` (`399030444e0ab0cc8b4e199870fb20b863846f34`) | `/data/violet/x48-staging/arc/candidate/arc_agi_1/` | `/data/violet/x48-staging/arc/grader/arc_agi_1/` | `400` public eval (`419` test items: **`396` X-29 clean**, **`4` VSA-exposed**, **`8` TRM lexical-probe flagged** separated) |
| **HLE (Text-Only)** | `cais/hle` (`5a81a4c7271a2a2a312b9a690f0c2fde837e4c29`) | `/data/violet/x48-staging/hle/candidate/` | `/data/violet/x48-staging/hle/grader/` (`0700`) | **`2,158` text-only staged** (`513` MCQ + `1,645` exactMatch) vs **`342` multimodal `out_of_modality_scope`** quarantined |
| **Held-Out Stateful Multi-Turn & Tool Benchmark** | Violet Wave 7–8 sealed stateful suite (disjoint from `X-50`/`X-49` dev & `Split::Train`) | `/data/violet/x48-staging/stateful_chat/candidate/` | `/data/violet/x48-staging/stateful_chat/grader/` (`0700`) | `N >= 64` multi-turn episodes (`4–8` turns/episode): cross-turn state updates, hidden contradictions, uncertainty-calibrated clarification, and `Metron` solver/compiler tool calls |

### Strict Custody & Overlap Invariants
1. **Candidate-Grader Physical Split:** Candidate JSONs contain zero reference outputs/answers; `0700` `grader/` (`0600` files) is read exclusively by the standalone offline scorer after candidate outputs and SHA-256 digests are frozen.
2. **Contamination & Modality Quarantine:** The `4 + 4 + 8` `X-29`-exposed/flagged ARC IDs are reported strictly outside the `N = 512` (`396 + 116`) clean primary denominator, and the `342` multimodal `HLE` items remain quarantined outside the `2,158` text-only denominator (`HLE-a/b`). Any new `X-50`/`X-49` `Split::Train` shard must re-pass `custodian_overlap_attestation` (`overlap_audit == 0`) prior to `X-48` execution.
3. **Zero-Upload Policy:** Never upload any `ARC`, `HLE`, stateful holdout, `Custodian1024`, or `aporia/evaluation/*` files to Colab, Hugging Face, or external remotes.

---

## 2. Evaluation Arms (`A0–A6` Across ARC, `HLE-a/b`, and Stateful Multi-Turn Holdout)

| Arm ID | Description | Purpose |
| --- | --- | --- |
| **`A0`** | Heuristic / trivial grid-copy & majority/abstention floor | Sanity floor on clean ARC (`512`) & calibration |
| **`A1`** | Untuned library base model (`Qwen2.5-Coder` / `open-dcoder-0.5B` without JEPA or `Metron`) | Raw translator-only baseline |
| **`A1b`** | **`C0b` No-JEPA Brutal Baseline** (compact `<= 3B` Q4 + `Metron` `GridDsl`/`Z3`/`rustc` tools + equal-compute `k=1` search) | **Decisive external test that Stateful JEPA adds value beyond `<= 3B` LLM + symbolic tools** |
| **`A2`** | `X-50` Promoted Stateful `B.A.R.B.` (`k = 1`, `zero`/`shuffled` latent ablation) | Isolate latent representation causality out-of-distribution |
| **`A3`** | `X-50` Promoted Stateful `B.A.R.B.` (`k = 1`, `real` stateful `W_K^{(t)}`) | Single-step JEPA latent inference |
| **`A4`** | `X-50` Promoted Stateful `B.A.R.B.` (`k = 32`, `real` stateful `W_K^{(t)}` + `Titans`) | Full recurrent latent deliberation (`0 B` KV growth, `<= 3,072 MiB` VRAM) |
| **`A5`** | `A4` + **`Metron` Symbolic Verification Loop** (`GridDsl` candidate replay on ARC; `Z3`/`Varisat`/`rustc` witness checks on `HLE` & Stateful Multi-Turn) | Full deterministic neuro-symbolic `B.A.R.B. + Metron` stack |
| **`A6`** *(Conditional)* | **`X-49` Promoted `Q-B.A.R.B.` Real-Valued MPS + `TRM` + `Metron`** (included iff `X-49` passes its `Arm B`/`C` kill-switch) | Test multi-hypothesis MPS advantage on ambiguous ARC rules, `HLE-b` selective calibration, and partially observable multi-turn episodes |

---

## 3. Promotion & Stopping Rules

1. **Clean ARC-AGI-1/2 (`396 + 116 = 512` clean tasks, official `pass@2` + cell-F1):** `A5` (and `A4` on unverified direct decode) must significantly improve over `A1`, `A2` (`zero`/`shuffled`), and `A1b` (`C0b` no-JEPA brutal baseline) under exact paired McNemar (`p < 0.05`) with `A4 >= A3` (`k=32` non-inferior/improving over `k=1`).
2. **Text-Only `HLE` (`2,158` items: `HLE-a` exact accuracy + `HLE-b` `RMS-ECE` / selective `AUC-RC`):** `A5` (and `A6` if active) must improve selective risk-coverage (`AUC-RC`) and `RMS-ECE` calibration over `A1` and `A1b` — abstaining honestly via `EnergyHead` rather than hallucinating high-confidence wrong answers.
3. **Held-Out Stateful Multi-Turn Conversation & Tool Suite (`N >= 64` episodes):** `A5`/`A6` must beat `A1b` (`C0b`) and `A2` (`p < 0.05`) on multi-turn constraint retention, contradiction refusal, clarification efficiency, and verified tool execution within **`<= 3,072 MiB` peak app VRAM**, **`<= 3,584 MiB` `dmem`/RSS**, **`0 B` swap**, and **`0 B` retained VRAM** on `fedora-blade` and `g15-01`.
