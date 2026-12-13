# Study X-45 Sealed Results (`B.A.R.B.` inside `Leonardo` — Multi-Session Grounding, Compact `SurfaceIR` v2, Rust Sans-I/O SWE & `Q8_0`-Aware WSP)

## 1. Plain-English Executive Summary

Study `X-45` trained and evaluated the **`B.A.R.B.` (*Bad Ass Robot Boy*)** `1.5B` model family (`barb-0.4-q25c-1.5b`, derived from `Qwen2.5-Coder-1.5B-Instruct`) running inside the **Leonardo** pure-Rust agentic harness (`mistralrs-v0.9.5` `Q8_0` UQFF, `prefix_cache_n = 16`, `kv_tokens = 1536`) across **all 7 splits** (`Train-Fit`, `Train-Holdout`, `Calib32`, `SansIO-Train`, `SansIO-Holdout`, `Legacy-Confirm`, and `Confirm256`) for **`1.28 CU` total Colab compute** (against a `5.00 CU` ceiling; `Active assignments: 0`, `Usage rate: 0.00/hr`) and **`<= 2,991.9 MiB` peak VRAM** on `fedora-blade` (`<= 3,584 MiB` kernel `dmem` cap, `0 B` retained VRAM, `0` server errors across all GPU slots).

### Headline Takeaways
1. **Massive `+53.12 pp` Multi-Session Breakthrough (`Compact-SurfaceIR` v2 + `packet_norm` Hybrid Retrieval):**
   - On sealed **`Confirm256`** (`N = 256`, `2,500 ms` warm deadline), our preregistered nominee **`x45-compact-sir-sft1/hybrid`** (`barb-0.4-q25c-1.5b`) jumped from incumbent `x44-direct-dnf-sft1/lexical`'s **`93/256` (`36.33%`)** to **`229/256` (`89.45%` under deadline; `234/256 = 91.41%` uncensored)** — a **`+53.12 pp` paired gain (`+136 net`, `142W/6L`, simultaneous `1 - 0.05/12` Clopper–Pearson LB `+0.398 > 0`, exact sign-test `p = 3.85e-35`)**.
   - Wrong admissions collapsed by **`91.7%`** (`84 -> 7`), control failures collapsed by **`96.0%`** (`25 -> 1`), syntax errors fell to **`0/256`**, and warm latency cleared the ceiling (**`p95 = 2,320.4 ms <= 2,500 ms`**, fixing `X-44`'s `3,182.1 ms` `SurfaceIR` v1 latency breach).
2. **`PersistentHybridIndex` + Pure-Rust `packet_norm` Flipped a `-3.12 pp` Loss into a `+24.22 pp` to `+25.78 pp` Landslide Win:**
   - Adding zero-oracle provenance tagging (`[TRUSTED]`/`[UNTRUSTED]`) and visible synonym alias bindings (`Aliases: syn=var`) turned Hybrid vs. Lexical retrieval into **`+22.66 pp` to `+25.78 pp`** (`+58` to `+66` net wins, `p <= 5.3e-17`, all `PROMOTE_ELIGIBLE`) across every single `X-45` arm on sealed `Confirm256`.
3. **Sharp Representation Split Between `Compact-SurfaceIR` and `Direct-DNF` (Why Autonomous Promotion Remains Scoped):**
   - **`x45-direct-dnf-sft1/hybrid`** achieved **`206/256` (`80.47%`, `+44.14 pp`, `130W/17L`, `p = 4.83e-23`, `p95 = 2,150.6 ms`)** with **`0/256` control failures (`ctrl0 = true` across all `608` multi-session worlds!)**, **exact `62/64` (`96.88%`, `0W/0L`, `p95 = 924.0 ms`) parity on `Legacy-Confirm`**, and **`10/12` compiled / `6/12` uncensored passes on `SansIO-Holdout`** (beating `x44`'s `9/12` compiled / `5/12` uncensored).
   - Conversely, **all three `Compact-SurfaceIR` arms** (`x45-compact-sir-sft1`, `x45-grad-ctrl`, `x45-wsp-tuned`) reached **`229–231/256` (`89.45%–90.23%`)** on `Confirm256` and **`7/12` uncensored passes (`+2` over `x44`)** on `SansIO-Holdout`, **but dropped to `41/64` (`64.06%`, `-32.81 pp`, `0W/21L`, `16–17` out-of-contract / ambiguous outputs)** on unnormalized single-turn `Legacy-Confirm` and left `1–2` control failures on `Confirm256` (`ctrl0 = false`).
   - **Promotion Verdict:** Under preregistered rules, **`x45-compact-sir-sft1/hybrid` (`barb-0.4-q25c-1.5b`) is `SCOPED_ONLY` (not autonomously promoted as a drop-in legacy replacement)** due to `Legacy-Confirm` regression (`-32.81 pp > 1.0 pp`) and `ctrl = 1 > 0`. **`x45-direct-dnf-sft1/hybrid` satisfies every single non-`H1` deployment gate** (`+44.14 pp`, `CP_LB = +0.294 > 0`, `ctrl0 = true`, `wa 30 <= 84`, `Legacy-Confirm 62/64 = 0.00 pp` loss, `SansIO-Holdout` non-regression, `p95 = 2,150.6 ms <= 2,500 ms`), falling short only of the `H1 >= 231/256` sufficiency ceiling (`206/256`).
4. **`Q8_0`-Aware Weight-Space Programming (`x45-wsp-tuned`) — Pilot Falsified on `Train-Holdout`, Non-Destructive Mechanical Success + `231/256` (`H1 = true`) on Sealed `Confirm256`:**
   - **Pre-Confirm Dual-Control Pilot (`FALSIFIED / NOT PROMOTED`):** On `Train-Holdout` (`N = 128`), `x45-wsp-tuned/hybrid` scored `120/128` (`93.75%`) vs. zero-edit parent `119/128` (`92.97%`; `+1` net, `2W/1L`, `p = 0.5000`, `wa 1 -> 2`) and trailed the `0.053 CU` matched-rank `r = 4` gradient control `x45-grad-ctrl/hybrid` (`123/128 = 96.09%`, `-3` net). It therefore failed the preregistered `>= +7` net-win & `p < 0.05` pilot gate and was **not** nominated.
   - **Mechanical & Sealed Holdout Observation (Reported Without Retroactive Promotion):** At `0 CU`, `wsp-apply` (`recipe_b.json`) cleanly eliminated **`39 -> 0`** `Q8_0` inflated blocks (`max_block_inflation 1.1162 -> 1.0500`, `q8_signal_retention = 1.0000`, `wsp-audit PASS`) with zero capability damage across every split. On sealed `Confirm256`, `x45-wsp-tuned/hybrid` actually reached **`231/256` (`90.23%`, `H1 = true`, `236/256` uncensored)** (`+2` net vs. parent `4W/2L`, `p = 0.3438`, `INCONCLUSIVE`; `+1` vs. `x45-grad-ctrl` `230/256`), though with `ctrl = 2` vs. `1`. Per strict preregistration discipline, WSP remains **`not_promoted`**; this nuanced outcome motivates dedicated paradigm refinement in the Study `X-45` 4-way colloquium.
5. **Executable Pure-Rust Sans-I/O SWE Generalization (`24` Tasks, `#![forbid(unsafe_code)]`):**
   - `SansIO-Train` (`N = 12`): All four `X-45` arms achieved **`12/12` compiled, `12/12` pure, `12/12` uncensored pass** (`8/12` under `2.5s`) vs. `x44`'s `10/12` compiled / `6/12` uncensored (`3/12` under `2.5s`).
   - `SansIO-Holdout` (`N = 12`, unseen disjoint protocol state machines): `x45-compact-sir-sft1`, `x45-wsp-tuned`, and `x45-grad-ctrl` all rose from **`5/12` (`x44`) -> `7/12` uncensored pass** (`12/12` pure, `3/12` under `2.5s`); `x45-direct-dnf-sft1` reached **`10/12` compiled / `6/12` uncensored** (`2/12` under `2.5s`).
6. **Shadow `F-185` Differential Verification:**
   - Pairing `x44-direct-dnf-sft1/hybrid` against `x45-compact-sir-sft1/hybrid` on `Confirm256` produced `143` disagreements, `82` replayable Z3 witnesses, **`106` wrong admissions prevented** at `6` groundable answers lost (**`+50.24 pp` matched-coverage error reduction**, **`0.0%` shadow-gated selective error**).

---

## 2. Complete Quantitative Results Across All 7 Splits

### 2.1 Sealed `Confirm256` (`N = 256`, `2,500 ms` Warm Deadline, `fedora-blade` `Q8_0`)

| Arm / Retriever | Repr | Pass (`<=2.5s`) | Uncensored | `wa` (`u`) | `ctrl` (`u`) | `syn` | `ooc` | `to` | `p95` (ms) | `H1 >= 231` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `x44-direct-dnf-sft1/lexical` *(incumbent)* | `direct_dnf` | `93/256` (`36.33%`) | `93` | `84` (`84`) | `25` (`25`) | `5` | `0` | `0` | `1,563.8` | `false` |
| `x44-direct-dnf-sft1/hybrid` | `direct_dnf` | `117/256` (`45.70%`) | `118` | `106` (`108`) | `25` (`25`) | `11` | `0` | `3` | `1,589.5` | `false` |
| `x45-direct-dnf-sft1/lexical` | `direct_dnf` | `148/256` (`57.81%`) | `148` | `49` (`49`) | **`0`** (`0`) | `11` | `0` | `0` | `1,608.3` | `false` |
| **`x45-direct-dnf-sft1/hybrid`** | `direct_dnf` | **`206/256` (`80.47%`)** | `208` | `30` (`31`) | **`0`** (`0`) | `10` | `0` | `4` | `2,150.6` | `false` |
| `x45-compact-sir-sft1/lexical` | `compact_sir` | `167/256` (`65.23%`) | `167` | `42` (`44`) | `1` (`1`) | `0` | `25` | `3` | `2,315.0` | `false` |
| **`x45-compact-sir-sft1/hybrid`** *(nominee)* | `compact_sir` | **`229/256` (`89.45%`)** | **`234`** | **`7`** (`7`) | `1` (`1`) | **`0`** | `10` | `5` | **`2,320.4`** | `false` |
| `x45-grad-ctrl/lexical` | `compact_sir` | `164/256` (`64.06%`) | `165` | `38` (`42`) | `1` (`1`) | `1` | `26` | `7` | `2,334.5` | `false` |
| `x45-grad-ctrl/hybrid` | `compact_sir` | `230/256` (`89.84%`) | `234` | `8` (`8`) | `1` (`1`) | `0` | `7` | `4` | `2,330.2` | `false` |
| `x45-wsp-tuned/lexical` | `compact_sir` | `167/256` (`65.23%`) | `167` | `45` (`47`) | `2` (`2`) | `0` | `21` | `3` | `2,322.8` | `false` |
| `x45-wsp-tuned/hybrid` *(unpromoted WSP)* | `compact_sir` | **`231/256` (`90.23%`)** | **`236`** | `8` (`8`) | `2` (`2`) | `0` | `6` | `5` | `2,360.5` | **`true`** |

**Key Paired Contrasts on Sealed `Confirm256` (Simultaneous `1 - 0.05/12` Clopper–Pearson Bounds):**
- `x45-compact-sir-sft1/hybrid` vs. `x44-direct-dnf-sft1/lexical`: **`+53.12 pp`** (`+136 net`, `142W/6L`, `CI [+0.398, +0.639]`, `p = 3.85e-35`, `PROMOTE_ELIGIBLE`).
- `x45-direct-dnf-sft1/hybrid` vs. `x44-direct-dnf-sft1/lexical`: **`+44.14 pp`** (`+113 net`, `130W/17L`, `CI [+0.294, +0.568]`, `p = 4.83e-23`, `PROMOTE_ELIGIBLE`).
- `x45-grad-ctrl/hybrid` vs. `x44-direct-dnf-sft1/lexical`: **`+53.52 pp`** (`+137 net`, `144W/7L`, `CI [+0.400, +0.644]`, `p = 1.14e-34`, `PROMOTE_ELIGIBLE`).
- `x45-wsp-tuned/hybrid` vs. `x44-direct-dnf-sft1/lexical`: **`+53.91 pp`** (`+138 net`, `143W/5L`, `CI [+0.408, +0.644]`, `p = 1.60e-36`, `PROMOTE_ELIGIBLE`).
- `x45-wsp-tuned/hybrid` vs. `x45-compact-sir-sft1/hybrid`: `+0.78 pp` (`+2 net`, `4W/2L`, `CI [-0.038, +0.053]`, `p = 0.3438`, `INCONCLUSIVE`).
- Hybrid vs. Lexical (`packet_norm`): `x45-compact-sir-sft1` **`+24.22 pp`** (`64W/2L`, `p = 3.00e-17`); `x45-direct-dnf-sft1` **`+22.66 pp`** (`59W/1L`, `p = 5.29e-17`); `x45-grad-ctrl` **`+25.78 pp`** (`68W/2L`, `p = 2.11e-18`); `x45-wsp-tuned` **`+25.00 pp`** (`66W/2L`, `p = 7.95e-18`).

### 2.2 Sealed `Legacy-Confirm` (`N = 64`) & `SansIO-Holdout` (`N = 12`)

| Arm | `Legacy-Confirm` (`N = 64`) | `Legacy` `wa`/`ooc` | `Legacy` `p95` | `SansIO-Holdout` (`<=2.5s` / unc) | Compiled / Pure | `SansIO-Holdout` `p95` |
|---|---:|---:|---:|---:|---:|---:|
| `x44-direct-dnf-sft1` | **`62/64` (`96.88%`)** | `2` / `0` | `925.9 ms` | `3/12` / `5/12` | `9/12` / `12/12` | `4,051.9 ms` |
| `x45-direct-dnf-sft1` | **`62/64` (`96.88%`)** | `2` / `0` | **`924.0 ms`** | `2/12` / `6/12` | **`10/12`** / `12/12` | `4,208.4 ms` |
| `x45-compact-sir-sft1` | `41/64` (`64.06%`) | `7` / `16` | `1,369.7 ms` | `3/12` / **`7/12`** | `8/12` / `12/12` | `4,201.3 ms` |
| `x45-grad-ctrl` | `41/64` (`64.06%`) | `6` / `17` | `1,360.2 ms` | `3/12` / **`7/12`** | `8/12` / `12/12` | `4,254.1 ms` |
| `x45-wsp-tuned` | `41/64` (`64.06%`) | `6` / `17` | `1,258.8 ms` | `3/12` / **`7/12`** | `8/12` / `12/12` | `4,300.2 ms` |

*`Legacy-Confirm` Diagnostic Note:* All `64/64` `x45-compact-sir-sft1` outputs parsed as valid JSON (`bad_json = 0`, `54` `"g"`, `10` `"a"`), indicating the `16–17` `ooc` failures stem from single-turn legacy prompt/operator lowering mismatch (`==`, `>=`, `>`, `<=`, or `"a"` abstentions on unnormalized legacy phrasing) rather than malformed JSON.

### 2.3 Public Screening Splits (`Train-Fit`, `Train-Holdout`, `Calib32`, `SansIO-Train`)

| Arm (Hybrid on Worlds) | `Train-Fit` (`128`) | `Train-Holdout` (`128`) | `Calib32` (`32`) | `SansIO-Train` (`12`, `<=2.5s`/unc) |
|---|---:|---:|---:|---:|
| `x44-direct-dnf-sft1` | `60/128` (`46.88%`) | — | — | `3/12` / `6/12` |
| `x45-direct-dnf-sft1` | `106/128` (`82.81%`) | `104/128` (`81.25%`) | `30/32` (`93.75%`) | `8/12` / `12/12` |
| `x45-compact-sir-sft1` | `121/128` (`94.53%`) | `119/128` (`92.97%`) | `28/32` (`87.50%`) | `8/12` / `12/12` |
| `x45-wsp-tuned` | `121/128` (`94.53%`) | `120/128` (`93.75%`) | `29/32` (`90.62%`) | `8/12` / `12/12` |
| `x45-grad-ctrl` | `121/128` (`94.53%`) | **`123/128` (`96.09%`)** | `29/32` (`90.62%`) | `8/12` / `12/12` |

---

## 3. Compute Accounting, Hardware Compliance & Provenance

- **Colab Total Compute (`1.28 CU` / `5.00 CU` Cap; `Active assignments: 0`, `Usage rate: 0.00/hr`):**
  - Stage-1 `x45-direct-dnf-sft1` (`G4` Blackwell `sm_120`, `N=1,792`, `1 ep`, `r=16`, `mean_sft_loss=0.05196`, `227.94 s`) + `x45-compact-sir-sft1` (`G4`, `N=1,792`, `1 ep`, `r=16`, `mean_sft_loss=0.0492`, `220.86 s`): **`~1.23 CU`** combined.
  - Matched-rank gradient control `x45-grad-ctrl` (`L4` `sm_89`, `N=128`, `1 ep`, `r=4`, `lr=5e-5`, `mean_sft_loss=0.00017`, `52.3 s`): **`0.053 CU`**.
  - `Q8_0` WSP pass (`wsp-profile`, `wsp-apply`, `wsp-audit`) & all 25+ Blade evaluations: **`0.00 CU`**.
- **Workstation (`fedora-blade`) Hardware Envelope:** All `15/15` sealed holdout GPU slots passed with `vram_cap_ok = true`, `max_peak_vram = 2,991.9 MiB <= 3,584.0 MiB`, `zero_retained_vram_ok = true` (`0 B`), `errors = 0`, and verified `prefix_cache_n = 16`.
- **Immutable Artifact Digests (`SHA-256`):**
  - `x45_confirm_nomination.json`: `45f4cb89fc412fe0a740efe95ad4028512192ca89240e0b380d40717fb55978a`
  - `eval-calib/x45_study_calib_report.json`: `b22e36a6e6e5a3c0278157b5156d88430deb1fc9682a57cb1a1b42b29441946e`
  - `eval-trainholdout/x45_study_trainholdout_report.json`: `990ab041d3401d4c196769934e96fcdb403d81e0efbb5ee71991e418a6437d88`
  - `eval-sansio-holdout/x45_study_sansio_holdout_report.json`: `539f0dc3153b96f5b8fcf574c0d32d7c6d0a6eac81e6cf120cece6e3a2df4865`
  - `eval-legacy-confirm/x45_study_legacy_confirm_report.json`: `98e4cd59003bc487daf4cc2853c43db10ab16228786e0e460fdd633bc38f3db4`
  - `eval-confirm256/x45_study_confirm256_report.json`: `3f8bcd9f061cb1390a95285b6b40317ecae63d37c01ddd697c3a96957b8cc4e4`
  - `x45-compact-sir-sft1` (`model.safetensors` / `q8_0-0.uqff`): `d99232ced29f6c20bef5835c5c88dc0383f8a06a3ac2f264c2c0b1488de70fa8` / `2123b518afa732cbb3707f89cea8d1f0f47614400a862c85ad5210cef9d73d82`
  - `x45-direct-dnf-sft1` (`model.safetensors` / `q8_0-0.uqff`): `b7f409ffee1e3ce9779d068bb77aacd01cb3454e776104b9aa956147eef34494` / `78f02345453757360986090bebe60dee95ebcd072eda830465cdad6cd25b0450`
  - `x45-wsp-tuned` (`model.safetensors` / `q8_0-0.uqff`): `5bd854a4e39cc2c997635ea7f8c89424008bd9e766c4f2809ba6f63927e39b1f` / `1aecd37ee4d9f9c39198819c15ee4a5362cc0e7a2137a6cda288b438352bd33c`
  - `x45-grad-ctrl` (`model.safetensors` / `q8_0-0.uqff`): `9e394ffe2249981e218348d67f0d7ee679229ac9836880a1c41290bb35e1d758` / `0ec5c1d6241ad7465eea6fdaedac1382e792ab3d3fd41f0b8706035c462b8497`
