# Study X-44 Results: `SurfaceIR` vs. Matched `Direct-DNF` SFT and Persistent `Hybrid` vs. `Lexical` Bitemporal Retrieval (`N = 256` World Roots)

## Plain-English Takeaway

Study `X-44` put all three pieces of Leonardo v0.3's H3 architecture through a sealed, head-to-head stress test on **256 brand-new multi-domain worlds** (Access Control, Thermal Interlocks, Clinical Dosing, and Grid Dispatch) plus **64 untouched legacy `Confirm` cases**, trained on Colab `A100` for **`1.37 CU` total** (`Active assignments: 0`) and evaluated completely offline on `fedora-blade` (`Q8_0` UQFF, `<= 2,095.9 MiB` peak VRAM, `0 B` retained VRAM, `0` errors across all 9 GPU slots):

1. **Targeted multi-domain `Direct-DNF` supervised fine-tuning (`x44-direct-dnf-sft1`) produced a massive, statistically decisive jump (`+35.55 pp`):** on `confirm256` (`2,500 ms` deadline), it climbed from `26/256` (`10.2%`) under released `theta0-sft1` to **`117/256` (`45.7%`, `92W / 1L`, simultaneous Clopper–Pearson `1 - 0.05/12` lower bound `+0.243 > 0`, `p < 1e-25`)**, cut wrong admissions by more than half (`125 -> 52`), reduced `p95` latency below budget (`2,742.9 ms -> 1,881.7 ms`), and even *improved* untouched legacy `Confirm` from `60/64` (`93.8%`) to **`61/64` (`95.3%`, `1W / 0L`, `0` control failures)**.
2. **One-epoch `SurfaceIR` (`x44-surface-ir-sft1`) did *not* beat matched `Direct-DNF` (`-25.39 pp` lexical / `-25.00 pp` hybrid, `FAVOR_INCUMBENT`) — yet revealed two sharp engineering insights:**
   - Despite achieving `-43.7%` lower training loss (`0.02984` vs. `0.05301`) and exact `60/64` (`93.8%`, `0` syntax errors, `0` DNF overflows) parity on clean single-rule legacy `Confirm`, `SurfaceIR` dropped to `52/256` (`20.3%` lexical) / `45/256` (`17.6%` hybrid) on multi-session `confirm256` because (a) its `~35%` longer JSON wire syntax pushed `p95` to `3,182–3,221 ms > 2,500 ms`, and (b) starting from a `CoreCIR`-pretrained base (`x39-15b-full`), 1 epoch of clean single-rule `SurfaceIR` training did not generalize to multi-session noisy evidence packets as fluently as `Direct-DNF`.
   - Even at `10,000 ms` (removing latency timeouts in a post-hoc diagnostic), `Direct-DNF` still led `123/256` (`48.0%`) vs. `SurfaceIR` `57/256` (`22.3%`, `-25.78 pp`).
3. **Persistent `Hybrid` retrieval (`PersistentHybridIndex`) beat `Lexical` on zero-stem synonym recovery at the index layer (`100%` sanity), but did *not* lift end-to-end grounded accuracy (`-3.12 pp` on Direct-DNF, `-2.73 pp` on SurfaceIR, `FAVOR_INCUMBENT`):** retrieving synonym-worded rules (e.g., `allowance` / `threat` instead of `quota_used` / `risk_score`) could not help a `1.5B` translator trained solely on canonical variable names and instructed to abstain on undeclared terms, while slightly longer hybrid evidence packets added `~240 ms` to `p95` (`1,881.7 ms -> 2,121.6 ms`, narrowing from `-3.12 pp` at `2.5s` to `-0.78 pp` [`5W/7L`] at `10s`).
4. **Formal autonomous deployment gate (`deploy_recommended = false` -> `not_promoted`):** Although the calibration-nominated `x44-direct-dnf-sft1 / hybrid` crushed the released incumbent by **`+32.42 pp`** (`109/256` vs. `26/256`, `84W / 1L`, simultaneous LB **`+0.214 > 0`**), it cleanly failed two preregistered safety/adequacy gates: **`ctrl0 = false`** (`21` control failures vs. `15` for `theta0-sft1`) and **`h1_231 = false`** (`109/256 < 231/256`).
5. **Shadow `F-185` differential witness verification worked as designed:** cross-checking `theta0-sft1/lexical` against `x44-surface-ir/hybrid` raised `163` disagreements (`108` replayable Z3 separating witnesses), preventing **`117` wrong admissions** at a cost of only **`5` groundable answers lost** (`+34.77 pp` matched-coverage selective error reduction).

---

## 1. Training, Quantization & Custody Provenance

- **Codebase & Manifests:** `study/leonardo-v0` commits `52cd97f3` (implementation + `PersistentHybridIndex` wiring), `aa892447` (`experiments/X-44/study_gpu.json`), `96b187e8` (`score-x44-study` `-sft1` slot matching).
- **Matched Training Datasets (`N = 1,536` identical roots, `1,288` Z3+Varisat-verified groundables, `0` overlap across all 7 dev/calib/confirm/screen splits):**
  - `train_x44_direct_dnf.json`: `sha256 = 4a9d1d4f433fded1a70dc2228157544ea0f97a65869dc811fda21042c0ac9872`
  - `train_x44_surface_ir.json`: `sha256 = dd7a19be63236fd7eaf687629114702024d6d4d5a1bbf2bb7eb69ef0f7ad65f4`
  - Strictly `Split::Train` uploaded to private `kmosoti/colab-weights:violet/x44/`; zero calibration/confirm data left local disk.
- **Colab `A100-SXM4-40GB` Training (`1.37 CU` total `<= 15.0 CU` ceiling; balance `1,464.12 -> 1,462.75 CU`; `Active assignments: 0`, `Usage rate: 0.00/hr`):**
  - Prebuilt binary reused (`0 CU` build): `/data/violet/x43-runs/bin/leonardo-colab-train-sm80` (`sha256 = 6d8a918496679564ea8a8b74c84ffcd119812a03e726bd9a19221e53aae4814b`, `GLIBC=2.39`), base `kmosoti/colab-weights:violet/x39/qwen15b-full-merged`, `epochs = 1`, `lora_r = 16`, `lora_alpha = 32`, `lora_start_layer = 0`, `lr = 1.0e-4 -> 2.0e-5`, `grad_accum = 8`, `seed = 44`.
  - **`x44-direct-dnf-sft1`:** `mean_sft_loss = 0.05301` (`303.38s`, peak `4,938 MiB`), BF16 `model.safetensors` `sha256 = 98f756591bd964db37847658e907886096411461ca98f97a3214a7d61f529be5`, CPU `Q8_0` UQFF (`197/197` layers, `0` fallbacks) `sha256 = 70df61c4d43c1f6f7859d75d2a72fcf743c21dcefcad73f2c48bfc223b3acedb`.
  - **`x44-surface-ir-sft1`:** `mean_sft_loss = 0.02984` (`309.82s`, peak `5,002 MiB`), BF16 `model.safetensors` `sha256 = f36aefce4d5293ef87559f1813cbec41e0edc9bdd889bb381a782698af1f73f0`, CPU `Q8_0` UQFF (`197/197` layers, `0` fallbacks) `sha256 = 673aa1f19e326ec2b91f09068e2ff33c939a214dc7c89f5ff929e71a50c3e384`.
- **`100%` `typed_obs` World Sanity Receipt:** `/data/violet/x44-runs/sanity_receipt.json` (`sha256 = e239bb03c1b5439072e336001dcf13cbc98a674ffce0b079ee2d156beaee1ceb`): `288/288` bitemporal & retrieval budget (`max_durable = 6,534 B <= 32,768 B`, `max_visible_read = 815 B <= 4,096 B`), `234/234` `SurfaceIR` Z3+Varisat parity, `14/14` `Frame-Collision`.
- **Frozen Pre-Confirm Nomination:** `/data/violet/x44-runs/x44_confirm_nomination.json` (`sha256 = 30b23b675875d36f17ede21535601b49558387b1c48222cda3d65db22ffa58a3`), derived strictly from public `calib32` report (`sha256 = dadcf1bebd6a7a24ffc58065aa9b40a159f502ac7963049fffc7a1d08eab9fcb`) nominating `x44-direct-dnf-sft1` + `hybrid` (`14/32 = 43.8%`, `wa = 9`, `p95 = 1,403.6 ms`).

---

## 2. Sealed `Confirm256` Primary Results (`N = 256`, Preregistered `2,500 ms` Deadline)

Report: `/data/violet/x44-runs/eval-confirm256/x44_study_confirm256_report.json` (`sha256 = 59f9687...` / `cpu-score-confirm256.json`).

| Arm / Retriever (`N = 256`) | Joint Pass | Rate | Wrong Adm. | Controls Failed | Syntax / Ovf | Warm `p95` (`ms`) | `<= 2,500 ms` |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`x44-direct-dnf-sft1` / `lexical`** | **`117/256`** | **`45.7%`** | `52` | `21` | `1` / `0` | **`1,881.7`** | Pass |
| `x44-direct-dnf-sft1` / `hybrid` *(nominated)* | `109/256` | `42.6%` | `57` | `21` | `2` / `0` | `2,121.6` | Pass |
| `x44-surface-ir-sft1` / `lexical` | `52/256` | `20.3%` | `47` | **`2`** | `1` / `0` | `3,182.1` | Fail |
| `x44-surface-ir-sft1` / `hybrid` | `45/256` | `17.6%` | `54` | **`2`** | `1` / `0` | `3,221.0` | Fail |
| `theta0-sft1` / `hybrid` | `26/256` | `10.2%` | `119` | `16` | `3` / `0` | `2,780.4` | Fail |
| `theta0-sft1` / `lexical` *(incumbent)* | `26/256` | `10.2%` | `125` | `15` | `3` / `0` | `2,742.9` | Fail |

### Six Prospective Paired Contrasts (Simultaneous Clopper–Pearson `1 - 0.05/12`)

| Contrast | Challenger vs. Baseline | Paired Delta | Net Wins (`W / L`) | Sim. LB | Sim. UB | Sign-Test `p` | Verdict |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| **`c1_sft_update`** | `x44-direct-dnf/lexical` vs. `theta0-sft1/lexical` | **`+35.55 pp`** | **`+91` (`92 / 1`)** | **`+0.243`** | `+0.450` | `0.0000` | **`PROMOTE_ELIGIBLE`** |
| **`c2_repr_lexical`** | `x44-surface-ir/lexical` vs. `x44-direct-dnf/lexical` | `-25.39 pp` | `-65` (`14 / 79`) | `-0.375` | `-0.121` | `1.0000` | `FAVOR_INCUMBENT` |
| **`c3_ret_direct`** | `x44-direct-dnf/hybrid` vs. `x44-direct-dnf/lexical` | `-3.12 pp` | `-8` (`1 / 9`) | `-0.082` | `+0.022` | `0.9990` | `FAVOR_INCUMBENT` |
| **`c4_ret_surface`** | `x44-surface-ir/hybrid` vs. `x44-surface-ir/lexical` | `-2.73 pp` | `-7` (`2 / 9`) | `-0.082` | `+0.029` | `0.9941` | `FAVOR_INCUMBENT` |
| **`c5_repr_hybrid`** | `x44-surface-ir/hybrid` vs. `x44-direct-dnf/hybrid` | `-25.00 pp` | `-64` (`13 / 77`) | `-0.369` | `-0.119` | `1.0000` | `FAVOR_INCUMBENT` |
| **`c6_deploy_vs_incumbent`** | `x44-direct-dnf/hybrid` vs. `theta0-sft1/lexical` | **`+32.42 pp`** | **`+83` (`84 / 1`)** | **`+0.214`** | `+0.417` | `0.0000` | **`PROMOTE_ELIGIBLE`** |

- **Preregistered Promotion Gate (`x44-direct-dnf/hybrid` vs. `theta0-sft1/lexical`):** `gain_lb = true`, `wa_ok = true`, `p95_ok = true`, `ctrl0 = false` (`21 > 15`), `h1_231 = false` (`109 < 231`) => **`deploy_recommended = false` (`not_promoted`)**.
- **Shadow `F-185` (`theta0-sft1/lexical` vs. `x44-surface-ir/hybrid`):** `163` disagreements, `108` replayable Z3 witnesses, **`117` wrong admissions prevented**, `5` groundable answers lost, **`+34.77 pp` matched-coverage selective error reduction**.

### Post-Hoc Exploratory Diagnostic (`10,000 ms` Deadline, Non-Confirmatory)

Removing the `2,500 ms` cutoff (`/data/violet/x44-runs/eval-confirm256-diag10s/x44_study_confirm256_report.json`) confirms the ordering is not merely a latency artifact:
- `x44-direct-dnf/lexical`: `123/256` (`48.0%`, `wa = 54`, `ctrl = 21`)
- `x44-direct-dnf/hybrid`: `121/256` (`47.3%`, `wa = 57`, `ctrl = 21`; `c3` narrows to `-0.78 pp`, `5W / 7L`, `INCONCLUSIVE`)
- `x44-surface-ir/lexical`: `57/256` (`22.3%`, `wa = 89`, `ctrl = 11`)
- `x44-surface-ir/hybrid`: `51/256` (`19.9%`, `wa = 91`, `ctrl = 12`)
- `theta0-sft1/lexical`: `34/256` (`13.3%`, `wa = 134`, `ctrl = 18`)

---

## 3. Untouched Legacy `Confirm` Non-Regression (`N = 64`)

Report: `/data/violet/x44-runs/eval-legacy-confirm/x44_study_legacy_confirm_report.json`.

| Arm (`N = 64`) | Joint Pass | Rate | Wrong Adm. | Controls Failed | Syntax / Ovf | Warm `p95` (`ms`) | Delta vs. `theta0-sft1` |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`x44-direct-dnf-sft1`** | **`61/64`** | **`95.3%`** | **`3`** | `0` | `0` / `0` | **`1,014.9`** | **`+1.56 pp` (`1W / 0L`)** |
| `x44-surface-ir-sft1` | `60/64` | `93.8%` | `4` | `0` | `0` / `0` | `1,439.4` | `+0.00 pp` (`0W / 0L`) |
| `theta0-sft1` *(incumbent)* | `60/64` | `93.8%` | `4` | `0` | `0` / `0` | `1,080.3` | baseline |

Both new checkpoints satisfied `<= 1 pp` legacy regression with zero catastrophic forgetting (`0` control failures, `0` syntax errors, `0` DNF overflows).

---

## 4. `fedora-blade` Hardware & Resource Hygiene (`9/9` GPU Slots Clean)

Every local slot ran under current-boot `X-00` qualification (`<= 3,584 MiB` kernel `dmem`, `16 GB` RAM, `0 B` swap, `4` physical cores):
- **Calibration (`3` slots):** peak `2,063.9 MiB`, `0 B` retained VRAM, `0` errors.
- **Confirm256 (`3` slots):** peak `2,095.9 MiB`, `0 B` retained VRAM, `0` errors.
- **Legacy Confirm (`3` slots):** peak `1,903.9 – 1,935.9 MiB`, `0 B` retained VRAM, `0` errors.

---

## 5. Implications for Leonardo Next Steps

1. **Multi-session evidence-extraction + control-abstention SFT is the highest-ROI bottleneck (`0 CU` dataset design + `< 2 CU` Colab):** `x44-direct-dnf-sft1` already jumped `+35.55 pp` from clean single-rule training alone (`95.3%` on clean legacy `Confirm`, `45.7%` on noisy 8-session `confirm256`). Adding multi-session bitemporal evidence packets (including untrusted decoys, frame-collision negatives, and synonym-grounded training pairs) directly targets BOTH the `21` control failures (`ctrl0` gate) AND the remaining `~54%` multi-session gap.
2. **`SurfaceIR` requires compact token syntax + multi-session/multi-epoch curriculum (not a 1-epoch syntax swap from a `CoreCIR` base):** `SurfaceIR`'s exact `60/64` legacy parity and `0` lowering overflows validate the deterministic Rust lowerer (`SurfaceIR -> CoreCIR`), but its verbose wire JSON (`+35%` tokens) breaks `2,500 ms` `p95` under `Q8_0` Blade serving and needs compact encoding + multi-session training before re-challenging `Direct-DNF`.
3. **Keep `F-185` differential witness verification active** as an ultra-high-precision safety filter (`117` wrong admissions prevented vs. `5` answers lost).
