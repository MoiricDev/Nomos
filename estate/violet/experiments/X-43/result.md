# Study X-43 Results — Same-Initialization `1.5B` Colab Online RLOO vs. Matched Verifier-Selected SFT + Contrastive (Gate 3)

- **Gate 3 Primary Hypothesis Verdict (`arm2-rloo` vs. Matched Supervised Baselines):** **`not_promoted` (RLOO REFUTED)** — On untouched sealed `X41Confirm` (`N = 120`: `96` primary compositional rewrite roots + `24` controls), direct online RLOO (`arm2-rloo`, exact binary `{0.0, 1.0}` quotient verification reward, `5,120` verifier calls) scored **`48/96` (`50.0%`)** groundable (`72/120 = 60.0%` overall) and **lost significantly** to BOTH matched-initialization `arm1-verifier-sft` (**`60/96 = 62.5%`**, `-12.50 pp`, `9W/21L/66T`, `arm1 > arm2` exact one-sided `p = 0.0214`) and 1-epoch diversified SFT `theta0-sft1` (**`66/96 = 68.75%`**, `-18.75 pp`, `4W/22L/70T`, `theta0-sft1 > arm2` exact one-sided `p = 2.67e-4`), while also incurring legacy forgetting on untouched legacy `Confirm` (`conditional_precondition`: `12/16` vs `16/16`, `56/64 = 87.5%` vs `60/64 = 93.75%`).
- **Scoped Supervised Incumbent Upgrade (`theta0-sft1`, `Split::Train` v3 1-Epoch Pure SFT, `0.655 CU` on A100):** **DECISIVE UPGRADE OVER INCUMBENT `x39-15b-full`** — On untouched sealed `X41Confirm` (`96` primary rewrites + `24` controls), `theta0-sft1` (`Q8_0` UQFF, `1,967.9 MiB <= 3,584 MiB`, `0 B` retained VRAM, `0` errors) achieved **`66/96` (`68.75%`)** vs incumbent `x39-15b-full`'s **`29/96` (`30.21%`)** (**`+38.54 pp`**, **`38W / 1L / 57T`**, 95% CI `[+28.1%, +49.0%]`, exact one-sided sign-test **`p = 7.28e-11`**), `24/24` exact controls (`12/12` exact contradiction + `12/12` exact ambiguity, `0` failures), cut wrong admissions by `51.7%` (`58 -> 28`), ran faster (`p95 = 1,416.6 ms` vs `1,619.3 ms`, `0` timeouts), and matched incumbent **`60/64` (`93.75%`)** identically across every stratum of untouched sealed legacy `Confirm` (`16/16` boundary, `16/16` conditional, `8/12` rewrite, `10/10` contra, `10/10` ambig, `4` wrong admissions, `0` malformed, `0` timeouts).
- **Pre-Training & Evaluation Git Revisions:** Protocol preregistered at `24b7fdda0036d54205762e7e0b558148a74df0d4`; Blade GPU evaluation executed at `da679986` on local bookmark `study/leonardo-v0`.
- **Implementation:** Pure **Rust 1.100.0** (edition 2024, `#![forbid(unsafe_code)]`, `<= 350` LOC/file across `155` `.rs` files verified via `xtask verify-boundaries`, `0` clippy warnings, zero Python research code).
- **Colab Compute & Hygiene Audit:** Single `A100-SXM4-40GB` (`sm_80`) session `violet-x43` (`H100` pool returned `HTTP 503` across 4 attempts at `0.00 CU`, triggering preregistered `A100` fallback). Total Study X-43 spend: **`17.67 CU`** (`1,481.79 -> 1,464.12 CU`, well under the `100.00 CU` ceiling). Immediately torn down via `xtask colab stop -s violet-x43`; verified **`Active assignments: 0`**, **`Usage rate: 0.00/hr`**, zero orphaned sessions. Zero `dev` or `confirm` data ever left `fedora-blade`.

---

## 1. Colab `A100` Training Provenance, Dataset Partitioning & Variance Diagnostics

1. **Diversified `Split::Train` v3 (`N = 1,536`, live Z3 + Varisat verified):**
   - `/data/violet/x43-runs/train_flywheel_v3.json` (`sha256=af96d7064b637fda9c444c76852751d0c16cbf70c23cead82661e8b34608d83c`, export receipt `cpu-export-flywheel-v3-r5.json`): `512` stratified replay clusters from `Split::Train` v2 + `896` fresh 16-family compositional Boolean/interval algebra rewrites + `64` compositional contradictions + `64` compositional ambiguities (`8,311` contrastive pairs, `1,723` live gate-repair pairs; `overlap(dev + x41_dev) = (id:0, prose:0)`, `overlap(confirm + x41_confirm) = (id:0, prose:0)`).
2. **Pre-Flight Reward-Variance Probes & Disjoint `Split::Train` Partitioning:**
   - **Stage 0 full-dataset SFT (`theta0-sft1`):** 1 epoch pure SFT (`lr=1e-4 -> 2e-5`, `192` steps, `478.4s`, `0.655 CU`, `mean_sft_loss = 0.06017`, `merged_weights_sha256 = 893f7503c74e5a7b58e3ece78cf966fe456db90f4a1f8c3cb3aa546092d3b64f`). Probing `theta0-sft1` on `train_flywheel_v3.json` (`32` prompts, `K=4, T=0.8`) yielded **`128/128` (`100.0%`) exact match (`mixed=0`, `0` RLOO steps)** — confirming full-dataset SFT saturated training prompts, leaving zero reward variance for on-policy RL.
   - **Raw `x39-15b-full` probe (`32` prompts, `K=4, T=0.9`):** yielded `pass@1 = 0.656`, `pass@4 = 0.656`, only **`1/32` (`3.1%`) mixed** (`20` all-pass, `11` all-fail, `26` malformed JSON), reproducing X-41's wrong-unanimity collapse.
   - **Stratified Disjoint `Split::Train` v3 Split (`idx % 6 == 0` vs `idx % 6 != 0`):** To give online RLOO a genuine, non-degenerate high-variance regime without ever touching `dev`/`confirm`, `train_flywheel_v3.json` was partitioned strictly inside `Split::Train` into:
     - `train_v3_warm256.json` (`N = 256`, `1,407` pairs, `sha256=15954d1ee4de4a01173daf104f8df1e59df779167214ed9ceb77f4f69b42e376`) -> trained shared warm-start **`theta0-warm256`** (`32` steps, `89.78s`, `mean_sft_loss = 0.25514`, `merged_weights_sha256 = 7b01f7990f6b7af4a5262991d34805a15c5d5f2768584f602f2a1240de96657d`).
     - `train_v3_online1280.json` (`N = 1,280` completely unseen `Split::Train` prompts, `6,904` pairs, `sha256=82c7afb6be118c67b04f92c540293cb692162ab29058239688c46032aeb8d577`) -> used identically by **Arm 1 (`verifier-sft`)** and **Arm 2 (`rloo`)** from `--local-base-dir /tmp/x43-theta0-warm256` with identical `seed = 4301`, `K = 4`, `T = 1.05`, `top_p = 0.98`, `max_new_tokens = 128`, `lr = 8e-5 -> 1e-5`, `grad_accum = 4`, and **`5,120` exact binary `{0.0, 1.0}` quotient verifier calls each**.

### Colab `A100-SXM4-40GB` Training Summary (`leonardo-colab-train-sm80`, `sha256=6d8a9184...`)

| Run / Arm | Init Source | Dataset (`Split::Train`) | Verifier Calls | Steps | Online `pass@1` / `pass@4` | `mixed` / `all_pass` / `all_fail` | Peak VRAM (MiB) | Wall (s) | Observed CU | Merged BF16 SHA-256 |
| --- | --- | --- | ---: | ---: | :---: | :---: | ---: | ---: | ---: | --- |
| `theta0-sft1` | `x39-15b-full` | `train_flywheel_v3` (`1,536`) | — | 192 | — (probe `1.000/1.000`) | `0 / 32 / 0` (probe) | 6,154 | 539.7 | 0.655 | `893f7503...` |
| `theta0-warm256` | `x39-15b-full` | `train_v3_warm256` (`256`) | — | 32 | — (probe `0.719/0.750`) | `2 / 22 / 8` (probe) | 5,642 | 126.8 | *(in session)* | `7b01f799...` |
| **Arm 1: `arm1-verifier-sft`** | `theta0-warm256` | `train_v3_online1280` (`1,280`) | **5,120** | 320 | **`0.865` / `0.901`** | `107 / 1,046 / 127` | 3,754 | 3,481.7 | 8.152 | `4abf98d4...` |
| **Arm 2: `arm2-rloo`** | `theta0-warm256` | `train_v3_online1280` (`1,280`) | **5,120** | 32 | `0.761` / `0.809` | `126 / 910 / 244` | 10,410 | 2,992.2 | 6.819 | `64ff4207...` |

- **Online rollout error accounting (`5,120` rollouts each):**
  - `arm1-verifier-sft`: `4,432` exact match, `421` wrong admission, `231` malformed JSON, `26` invalid/vacuous, `10` groundable abstentions, `0` non-canonical abstentions, `0` wrong control kinds.
  - `arm2-rloo`: `3,913` exact match, `845` wrong admission, `261` malformed JSON, `40` invalid/vacuous, `61` groundable abstentions, `0` non-canonical abstentions, `0` wrong control kinds.

---

## 2. Local `fedora-blade` Dev Screening & Frozen Pre-Confirm Nomination (`Q8_0` UQFF, `<= 1,968 MiB` VRAM, `0 B` Retained)

All checkpoints were deterministically CPU-quantized via `mistralrs quantize --cpu --seed 42 --isq q8_0` (`197/197` layers `q8_0`, `0` fallbacks, verified via `mistralrs uqff verify`) and evaluated under current-boot `X-00` (`hard_mib = 3,584 MiB`, `device_layers = ["0:28"]`, `dtype = "f32"`, `paged_attn = "off"`, `K = 1` greedy constrained, `witness` admission, `10,000 ms` deadline, `0` errors across every slot):

| Checkpoint (`Q8_0` UQFF, `witness`) | `X41Dev` Groundable (`19`) | `X41Dev` Controls (`12`) | `X41Dev` Wrong / Mal / TO | `X41Dev` vs `x39-15b-full` (`W/L`, `p`) | Legacy `Dev` (`64`) | `Bound` (16) | `Cond` (16) | `Rew` (12) | `Ctrl` (20) |
| --- | ---: | ---: | :---: | --- | ---: | ---: | ---: | ---: | ---: |
| `x39-15b-full` (incumbent) | `5/19` (`26.3%`) | `12/12` (`12` ex) | `12 / 0 / 0` | Baseline | `64/64` (`100.0%`) | `16/16` | `16/16` | `12/12` | `20/20` |
| `theta0-warm256` (shared init) | `8/19` (`42.1%`) | `12/12` (`12` ex) | `10 / 1 / 0` | `+15.8 pp` (`5W/2L`, `p=0.227`) | `57/64` (`89.1%`) | `16/16` | `13/16` | `8/12` | `20/20` |
| `arm2-rloo` (RLOO challenger) | `10/19` (`52.6%`) | `12/12` (`12` ex) | `8 / 1 / 0` | `+26.3 pp` (`6W/1L`, `p=0.0625`) | `60/64` (`93.8%`) | `16/16` | `16/16` | `8/12` | `20/20` |
| `arm1-verifier-sft` (matched Arm 1) | `12/19` (`63.2%`) | `12/12` (`11` ex) | `7 / 0 / 0` | `+36.8 pp` (`7W/0L`, `p=0.0078`) | **`62/64` (`96.9%`)** | `16/16` | `16/16` | `10/12` | `20/20` |
| `theta0-sft1` (1-ep pure SFT) | **`13/19` (`68.4%`)** | **`12/12` (`12` ex)** | **`6 / 0 / 0`** | **`+42.1 pp` (`8W/0L`, `p=0.0039`)** | `60/64` (`93.8%`) | `16/16` | `16/16` | `8/12` | `20/20` |

- **Pre-confirm nomination frozen BEFORE any confirm access:** `/data/violet/x43-runs/x43_confirm_nomination.json` (`sha256=7d7d9df5af4b1fced8939bc13b6785f054afa34352e7fbdc4a16d7f08dc241cc`, `2026-11-26T02:46:15Z`), locking `x39-15b-full`, `theta0-sft1`, `arm1-verifier-sft`, and `arm2-rloo` for untouched `X41Confirm` (`N = 120`) and the three X-43 checkpoints for untouched legacy `Confirm` (`N = 64`).

---

## 3. Untouched Sealed Confirm Results (`X41Confirm` `N = 120` & Legacy `Confirm` `N = 64`)

### A. Untouched Sealed `X41Confirm` (`N = 120`: `96` Independent Primary Compositional Rewrites + `12` Contradictions + `12` Ambiguities; `witness` Admission, `10,000 ms` Deadline)

| Arm (`Q8_0` UQFF, `K=1`) | Groundable (`96`) | Overall (`120`) | Contra (`12`, exact) | Ambig (`12`, exact) | Wrong Adm | Malformed | Timeout | Verifier Rej | `p50` (ms) | `p95` (ms) | Peak VRAM (MiB) |
| --- | ---: | ---: | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `x39-15b-full` (incumbent) | `29/96` (`30.21%`) | `53/120` (`44.17%`) | `12/12` (`10` ex) | `12/12` (`12` ex) | `58` | `0` | `0` | `10` | `829.7` | `1,619.3` | `1,967.9` |
| `arm2-rloo` (Direct Online RLOO) | `48/96` (`50.00%`) | `72/120` (`60.00%`) | `12/12` (`12` ex) | `12/12` (`12` ex) | `45` | `1` | `0` | `2` | `876.4` | `1,644.2` | `1,967.9` |
| `arm1-verifier-sft` (Matched Arm 1) | `60/96` (`62.50%`) | `84/120` (`70.00%`) | `12/12` (`10` ex) | `12/12` (`12` ex) | `33` | `0` | `0` | `3` | `903.0` | `1,894.7` | `1,967.9` |
| **`theta0-sft1` (1-ep `Train` v3 SFT)** | **`66/96` (`68.75%`)** | **`90/120` (`75.00%`)** | **`12/12` (`12` ex)** | **`12/12` (`12` ex)** | **`28`** | `1` | `0` | `1` | `839.8` | **`1,416.6`** | `1,967.9` |

- **`direct` vs. `witness` admission ablation on `X41Confirm`:** Under `direct` admission, wrong admissions rose across every arm (`x39-15b-full`: `68` with `11/12` contra; `arm2-rloo`: `47`; `arm1-verifier-sft`: `36`; `theta0-sft1`: `29`), confirming the Z3+Varisat Separating-Witness gate remains protective (`0` control failures, `1–10` invalid drafts blocked) at negligible latency cost.

### B. Paired Exact One-Sided Binomial Sign Tests on Untouched `X41Confirm` (`N = 96` Primary Rewrite Roots)

| Comparison (Challenger vs. Baseline) | Challenger | Baseline | Paired Delta | 95% Bootstrap CI | W / L / T | Exact One-Sided `p` | Gate Verdict |
| --- | ---: | ---: | ---: | --- | :---: | ---: | --- |
| **`arm2-rloo` vs. `arm1-verifier-sft`** *(Gate 3 primary)* | `0.5000` | `0.6250` | **`-0.1250`** | `[-0.2292, -0.0208]` | `9 / 21 / 66` | `0.9919` *(reverse `p = 0.0214`)* | **FAIL (RLOO loses)** |
| **`arm2-rloo` vs. `theta0-sft1`** *(Gate 3 strongest sup.)* | `0.5000` | `0.6875` | **`-0.1875`** | `[-0.2812, -0.0938]` | `4 / 22 / 70` | `0.99996` *(reverse `p = 2.67e-4`)* | **FAIL (RLOO loses)** |
| `arm2-rloo` vs. `x39-15b-full` *(RLOO sanity check)* | `0.5000` | `0.3021` | `+0.1979` | `[+0.0938, +0.3021]` | `24 / 5 / 67` | `2.73e-4` | RLOO learned cleanly |
| `arm1-verifier-sft` vs. `x39-15b-full` | `0.6250` | `0.3021` | **`+0.3229`** | `[+0.2188, +0.4375]` | `35 / 4 / 57` | **`1.68e-7`** | Strong supervised gain |
| **`theta0-sft1` vs. `x39-15b-full`** *(incumbent upgrade)* | **`0.6875`** | `0.3021` | **`+0.3854`** | `[+0.2812, +0.4896]` | **`38 / 1 / 57`** | **`7.28e-11`** | **DECISIVE UPGRADE** |
| `theta0-sft1` vs. `arm1-verifier-sft` | `0.6875` | `0.6250` | `+0.0625` | `[-0.0312, +0.1562]` | `14 / 8 / 74` | `0.1431` | SFT-full >= Verifier-SFT |

### C. Untouched Sealed Legacy `Confirm` (`N = 64`, `witness` Admission, Non-Regression Audit)

| Arm (`Q8_0` UQFF, `K=1`) | Groundable (`44`) | Overall (`64`) | `Bound` (16) | `Cond` (16) | `Rew` (12) | `Contra` (10) | `Ambig` (10) | Wrong Adm | Mal / TO | `p95` (ms) | Peak VRAM (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: | ---: | ---: |
| `x39-15b-full` (X-39 incumbent) | `40/44` (`90.91%`) | `60/64` (`93.75%`) | `16/16` | `16/16` | `8/12` | `10/10` | `10/10` | `4` | `0 / 0` | `984.5` | `1,935.9` |
| **`theta0-sft1` (1-ep `Train` v3 SFT)** | **`40/44` (`90.91%`)** | **`60/64` (`93.75%`)** | **`16/16`** | **`16/16`** | **`8/12`** | **`10/10`** | **`10/10`** | **`4`** | **`0 / 0`** | `995.2` | `1,935.9` |
| `arm1-verifier-sft` (Matched Arm 1) | `39/44` (`88.64%`) | `59/64` (`92.19%`) | `16/16` | `16/16` | `7/12` | `10/10` | `10/10` | `5` | `0 / 0` | `995.8` | `1,935.9` |
| `arm2-rloo` (Direct Online RLOO) | `36/44` (`81.82%`) | `56/64` (`87.50%`) | `16/16` | **`12/16`** | `8/12` | `10/10` | `10/10` | `4` | `0 / 0` | `962.6` | `1,935.9` |

---

## 4. Mechanistic Diagnosis & Architectural Conclusion for Leonardo

1. **Why Direct Online RLOO Lost Under Matched Budgets:** Starting from identical `theta0-warm256` on identical `1,280` unseen `Split::Train` v3 prompts (`5,120` exact binary `{0, 1}` verifier calls), `244/1,280` (`19.1%`) hard compositional prompts produced `0/4` passing rollouts (`all_fail`). Pure on-policy RLOO receives strictly zero advantage (`A_i = 0`) on `all_fail` prompts and took only `32` optimizer steps from `126` mixed groups, whereas `arm1-verifier-sft` converted all `1,280` prompts (`320` steps) into supervised + online-failure contrastive updates (`+12.50 pp` over RLOO, `p = 0.0214`). Even more strikingly, `theta0-sft1` — 1 clean epoch of diversified `Split::Train` v3 SFT costing only **`0.655 CU` (10.4× cheaper than RLOO's `6.819 CU`)** — beat RLOO by **`+18.75 pp` (`p = 2.67e-4`)**, lifted `X41Confirm` by **`+38.54 pp` (`p = 7.28e-11`, `38W/1L`)** over `x39-15b-full`, and preserved **exact `60/64` (`16/16` boundary, `16/16` conditional, `8/12` rewrite, `20/20` controls)** parity on untouched legacy `Confirm`.
2. **Governance & Leonardo Decision:**
   - **Charter Gate 3 (`Online RLOO`):** **`not_promoted`** — do NOT adopt online RLOO when verified gold synthesis is cheap (`0 CU` local Z3+Varisat generation) and supervised training strictly dominates at 10× lower CU cost with zero legacy confirm forgetting.
   - **Incumbent `1.5B` Model Upgrade (`theta0-sft1`):** Promote **`theta0-sft1` (`x43-15b-v3-sft1` `Q8_0` UQFF, `1,967.9 MiB`, `0 B` retained, `p95 = 1,416.6 ms`)** as the upgraded Leonardo `1.5B` formal proposer (`+38.54 pp` on unseen compositional rewrites, exact `60/64` legacy confirm parity).
   - **Deferral Status:** All three `Study X-40` gates (`X-41` retired, `X-42` scoped promotion, `X-43` RLOO refuted + `1.5B` supervised upgrade) are now closed with sealed confirm evidence. `7B` distillation remains deferred unless future error analysis on the remaining `30/96` (`31.25%`) `X41Confirm` residual proves `1.5B` capacity saturation rather than remaining `Split::Train` archetype gaps.

---

## 5. Provenance & SHA-256 Receipts

| Artifact / Receipt | Path | SHA-256 |
| --- | --- | --- |
| `Split::Train` v3 dataset (`N=1,536`) | `/data/violet/x43-runs/train_flywheel_v3.json` | `af96d7064b637fda9c444c76852751d0c16cbf70c23cead82661e8b34608d83c` |
| Stratified `warm256` slice (`N=256`) | `/data/violet/x43-runs/train_v3_warm256.json` | `15954d1ee4de4a01173daf104f8df1e59df779167214ed9ceb77f4f69b42e376` |
| Disjoint `online1280` slice (`N=1,280`) | `/data/violet/x43-runs/train_v3_online1280.json` | `82c7afb6be118c67b04f92c540293cb692162ab29058239688c46032aeb8d577` |
| Colab `sm_80` trainer binary (`0 CU` build) | `/data/violet/x43-runs/bin/leonardo-colab-train-sm80` | `6d8a918496679564ea8a8b74c84ffcd119812a03e726bd9a19221e53aae4814b` |
| Blade eval binaries (`lexical` / `flywheel`) | `/data/violet/x43-runs/bin/leonardo-{lexical,flywheel}` | `4d636b25...` / `29314e44...` |
| `theta0-sft1` BF16 / `Q8_0` UQFF | `/data/violet/x43-runs/models/violet/x43/theta0-sft1-{merged,uqff-q8_0}/` | `893f7503...` / `e7368b2f...` |
| `theta0-warm256` BF16 / `Q8_0` UQFF | `/data/violet/x43-runs/models/violet/x43/theta0-warm256-{merged,uqff-q8_0}/` | `7b01f799...` / `910eed3e...` |
| `arm1-verifier-sft` BF16 / `Q8_0` UQFF | `/data/violet/x43-runs/models/violet/x43/arm1-verifier-sft-{merged,uqff-q8_0}/` | `4abf98d4...` / `61f9f40b...` |
| `arm2-rloo` BF16 / `Q8_0` UQFF | `/data/violet/x43-runs/models/violet/x43/arm2-rloo-{merged,uqff-q8_0}/` | `64ff4207...` / `33e9f4e6...` |
| Frozen pre-confirm nomination | `/data/violet/x43-runs/x43_confirm_nomination.json` | `7d7d9df5af4b1fced8939bc13b6785f054afa34352e7fbdc4a16d7f08dc241cc` |
| Untouched `X41Confirm` report (`witness`) | `/data/violet/x43-runs/eval-x41-confirm/x43_report_witness.json` | Receipt `cpu-score-confirm.json` |
| Untouched legacy `Confirm` report (`witness`) | `/data/violet/x43-runs/eval-legacy-confirm/x43_report_witness.json` | Receipt `cpu-score-confirm.json` |
| Colab training receipts (`theta0`, `warm256`, `arm1`, `arm2`) | `/data/violet/x43-runs/colab-*-receipt.json` | Verified in `experiments/X-43/gpu.json` |
| Blade GPU worker receipts (`13` slots, `0` errors, `0 B` final VRAM) | `/data/violet/x43-runs/worker-x43-*.json` | All under current-boot `X-00` (`hard_mib=3584`) |
