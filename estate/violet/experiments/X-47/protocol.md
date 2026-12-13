# Study X-47 Protocol: Option C Phase 1–2 Training & Hierarchical Evaluation of `B.A.R.B. V0.2`

**State:** `ready` (prerequisites: `["X-45", "X-46", "X-46b"]`; ALL [X-46b `G1–G10`](../X-46b/result.md) PASSED at `0.00 CU`).  
**Primary Compute Cap:** **`<= 200.00 CU`** on Google Colab **`A100-SXM4-80GB`** (`10.99 CU/hr`; operator-authorized full-resource Option C budget, verified `Active assignments: 0` at teardown), followed by local `0.00 CU` evaluation on `fedora-blade` / Dell G15 (`<= 3,072 MiB` peak VRAM, `<= 3,584 MiB` RSS, `0 B` swap, `0 B` retained VRAM).

---

## 1. Training Authority, Lease & Two-Phase Option C Architecture

- **Corpus & Lease:** Strict `Split::Train`-only `/data/violet/barb-experiences-v0/train_experiences_v0.jsonl` (`24,977` records, `5,941` connected components across `S1–S5`, sha256 `b96788dbcab72bb72b59dbf4bbab654104d99c605a4bedd02cc7e5fffa799ab1`) governed by `/data/violet/barb-experiences-v0/train_lease_v1.json` (sha256 `88de16d097319e4d900798001483777b4bc960f9467286b6e25359bed405b1d9`; `overlap_audit == 0` verified in `/data/violet/x46b-runs/custodian_overlap_attestation.json`).
- **Base Models:** `answerdotai/ModernBERT-base` (`149M` F32 encoder, `598,635,032 B`, sha256 `340ac08b74eef0d7bdec2d7981a6a3d4249bf0e6aab60634b72ad02c2b8023a9`) + frozen `Qwen/Qwen2.5-Coder-1.5B-Instruct` (`1.5B` BF16 decoder, `3,087,467,144 B`, sha256 `c1b9b30e907950516ba3c646bdf570d8084c25a6410a0cdca80cf04b11bc13a8`).
- **Phase 1 (`256` effective updates, `G = 128`, `B = 64 x GA = 2`):** Real `ModernBERT-base` + `Perceiver (128x512)` trained with 2-pass sufficient-statistic signed off-diagonal Epps-Pulley `SIGReg` (`M = 128`), witness-certified 1-bit near-miss contrast, `--anchor-step 32` frozen `1,024`-root Procrustes coordinate anchor (`lambda = 0.25`), warmup `(steps/8).clamp(4, 16) = 16`, periodic checkpoints every `(steps/8).max(8) = 32` updates, and `512`-root anchor drift audit (`RMS <= 0.05`, `||Q* - I||_2 <= 0.10`, `L_sig <= 0.25`, `PR >= 8`). Gate to Phase 2: `>= 85%` on `128`-root Train monitor beating Jaccard & Dice controls.
- **Phase 2 (`192` effective updates, `R = 32` resident `BF16` Qwen, `--hf-bootstrap`):** Clean AdamW moment reset; warmup `16`, checkpoints every `24` updates, proportional 4-quartile deliberation curriculum (`q = 48`: `d_cap = 4 -> 8 -> 16 -> 32` across updates `1..48`, `49..96`, `97..144`, `145..192`), `TRM` (`k = 1..32`, truncated BPTT window `4`), 5-axis `EnergyHead` (including abstain/out-of-frame contrastive margins), and `SoftPrefixCodec` (`32 x 1536`) via teacher-forced `L_bridge` through **frozen** resident `BF16` `Qwen2.5-Coder-1.5B` (`!decoder.is_tracked()`). Blade `0.00 CU` rehearsal projection: `38.004 CU <= 200.00 CU` (`2.5x`, `95.009 CU` at `1x Blade`, `peak_vram_pool = 2,944.9 MiB`, `0 B` retained).
- **Mid-Phase-2 Early Abort (Monte Carlo Calibrated):** Evaluated at **exactly the `4` quartile steps (`48, 96, 144, 192`**, `4` checks x `31` `k`-transitions = `124` tests) on **two disjoint `N = 128` Train monitors (`M1`, `M2`, `seed = 47`)**. Naive `>= 2` root rules suffer `>= 99.96%` FWER (`1.0000` single-monitor). Under `/data/violet/x46b-runs/gate_simulation_receipt.json` (`100,000` trajectories), training aborts **only if BOTH `M1` AND `M2` drop by `>= 6` net roots (`>= 4.6875%`) at the same transition** (joint `FWER = 0.00863`, Wilson 95% upper `0.009222 <= 0.05`, `93.73%` single-check power on `-10%` collapse, `99.80%` on `-15%`).

---

## 2. Native Evaluation Envelopes (`B0–B6` + Candidate)

Primary Custodian panel: `/data/violet/x47-custodian/candidate/` (`N = 1,024` fresh disjoint worlds across `4 x 256` domains + `384` fresh `X-17` roots), graded strictly post-freeze against `0700` `/data/violet/x47-custodian/grader/`. Pre-confirm nomination lock (`requires_nomination = true`) remains mandatory on `Custodian1024`, `Confirm256`, `LegacyConfirm`, `SansioHoldout`, and `SansioBench48`.

| Arm | Kind (`EvalLadder`) | Model Artifact Path | Pinned Weight Digest (`SHA-256`) |
| --- | --- | --- | --- |
| **`B0`** | `b0_lexical` | Pure-Rust 4-domain heuristic (`b0_lexical_domains.rs`) | Compiled binary digest (`0 B` VRAM) |
| **`B1`** | `mistral_uqff` (`x45-direct-dnf-sft1`) | `/data/violet/x45-runs/models/violet/x45/direct-dnf-sft1-uqff-q8_0/q8_0-0.uqff` | `78f02345453757360986090bebe60dee95ebcd072eda830465cdad6cd25b0450` |
| **`B2`** | `mistral_uqff` (`x45-compact-sir-sft1`) | `/data/violet/x45-runs/models/violet/x45/compact-sir-sft1-uqff-q8_0/q8_0-0.uqff` | `2123b518afa732cbb3707f89cea8d1f0f47614400a862c85ad5210cef9d73d82` |
| **`B3`** | `mistral_uqff` (`x45-grad-ctrl`) | `/data/violet/x45-runs/models/violet/x45/grad-ctrl-uqff-q8_0/q8_0-0.uqff` | `0ec5c1d6241ad7465eea6fdaedac1382e792ab3d3fd41f0b8706035c462b8497` |
| **`B4`** | `mistral_uqff` (`x45-wsp-tuned`) | `/data/violet/x45-runs/models/violet/x45/wsp-b-uqff-q8_0/q8_0-0.uqff` | `1aecd37ee4d9f9c39198819c15ee4a5362cc0e7a2137a6cda288b438352bd33c` |
| **`B5`** | `mistral_safetensors` (`Qwen2.5-Coder-0.5B-Instruct`, `few_shot_train_examples = true` frozen 3-shot `Split::Train`) | `/data/violet/models/qwen2.5-coder-0.5b-instruct` (`model.safetensors`) | `f9523886352217ded3aeeef552b381af79d568c6d49a4b9e423288cea56b0a44` |
| **`B6`** | `open_dcoder_diffusion` (`open-dcoder-0.5B`, pure-Rust bidirectional `causal = false`, `mask_token_id = 151643`, `steps = 16`, `few_shot_train_examples = true` frozen 3-shot `Split::Train`) | `/data/violet/public-models/baselines/opendcoder/d0d86d5b99960c05258bb1f8265dd91564dbac67` | `59c1a005f4b672bdd3bbdab6258b283dff3b87bab5cc4bbc0d479e8388f77b6e` |
| **`V0.2`** | `barb_burn_native` | Deployed `barb-infer` + trained checkpoint (`--prefix-mode real\|zero\|shuffled`, `--modernbert-dir`, `--qwen-dir`, `--checkpoint`) | Recorded in `barb.x47.train.v1` + `eval-ladder` receipt |

---

## 3. Fixed-Sequence Promotion Cascade (`P0 -> P1 -> P2 -> P3 -> P4 -> P5`)

All primary confirmatory gates execute sequentially via `leonardo-flywheel score-x47-cascade`. Testing halts cleanly at the first failed gate (`alpha = 0.05` FWER preserved without cross-gate correction):

1. **`P0` Runtime, VRAM & Custody Preconditions:** `overlap_audit == 0` (`/data/violet/x46b-runs/custodian_overlap_attestation.json`), `M_peak <= 3,072 MiB` (`3,221,225,472 B`), final retained VRAM `== 0 B`, symbolic `p95 <= 2,500 ms` (`SansIO-Bench-48 p95 <= 5,000 ms`).
2. **`P1` Prefix Representation Ablation (`Custodian1024`, `N = 1,024`):** Deployed `B.A.R.B. V0.2` (`--prefix-mode real`) must beat **both** `--prefix-mode zero` and `--prefix-mode shuffled` via exact paired one-sided McNemar with 2-way **Holm-Bonferroni** (`alpha = 0.05`: `p_holm < 0.05` and positive delta on both).
3. **`P2` Native Ladder Dominance (`Custodian1024`, `N = 1,024`):** Deployed candidate (`k = 32, real`) must beat **ALL `6` neural baselines (`B1–B6`)** simultaneously under 6-way **Holm-Bonferroni** exact McNemar (`alpha = 0.05`), **plus** beat `B0` (`B0Lexical`, `p < 0.05`). Joint 6-contrast power on `N = 1,024` is `>= 88.12%` (`98.02%` per contrast for `>= 4 pp` / `+40` net gain).
4. **`P3` Deliberative Scaling Curve (`k = 1..=32` on `Custodian1024`, `N = 1,024`):**
   - **Endpoint superiority:** `acc(k=32) > acc(k=1)` with one-sided exact McNemar `p < 0.05`.
   - **Margin growth:** `mean_margin(k=32) - mean_margin(k=1) >= 0.02`.
   - **Positive monotone trend:** Positive OLS slope AND positive Spearman rank correlation across `k = 1..=32`.
   - **Calibrated adjacent non-inferiority (`31` transitions `k -> k + 1`):** EVERY transition satisfies **`acc(k) - acc(k+1) <= 0.014` (`delta_acc`)** AND **`mean_margin(k) - mean_margin(k+1) <= 0.009` (`delta_margin`)** (100k-trajectory Monte Carlo calibrated joint `FWER = 0.01158`, Wilson 95% upper `0.012262 <= 0.05`; `96.01%` single-step power against `-2.5%` regression).
5. **`P4` Equivalence Separation (`X-17`: `192` historical + `384` fresh = `576` roots):** Strict verified selection beats **both** `Jaccard` and `Dice` lexical controls under 2-way Holm-Bonferroni McNemar (`p_holm < 0.05`) AND achieves `> 50%` on the `192` exact `equal_bag` stratum (`> 0` separation where bag-of-tokens cannot distinguish equivalent from 1-bit near-miss).
6. **`P5` Pure-Rust Free-Form `SansIO-Bench-48` (`N = 48`):** Positive verified compile + `#![forbid(unsafe_code)]` / I/O-purity + held-test pass rate beating or matching baselines within `p95 <= 5,000 ms`, unlocking Study [X-48](../X-48/protocol.md).

---

## 4. Historical X-46 Artifact Reclassification (Exposed Diagnostic References Only)

The prior Study X-46 runs on `/data/violet/x46-runs/ladder/` and `/data/violet/x46-runs/scores/{confirm256,legacy_confirm,sansio_bench48,sansio_holdout}/` remain retained for provenance and diagnostic reference, **reclassified as exposed splits** (seen during X-46 development/iteration before `Custodian1024` was sealed). Primary confirmatory scoring (`P1–P3` & `P4` fresh slice) uses exclusively the sealed `/data/violet/x47-custodian/` (`N = 1,024` + `384` fresh `X-17`) and fresh post-`X-46b` runs; exposed `Confirm256`, `LegacyConfirm`, and `SansIO-Holdout` runs are secondary descriptive checks (`<= 1 pp` legacy regression check `ctrl0`) and MUST NEVER substitute for `Custodian1024`.
