# Study X-43 Preregistered Protocol (Gate 3: Same-Initialization `1.5B` Colab Online RLOO vs. Matched Verifier-Selected SFT + Contrastive)

## 1. Objective & Governance Binding

Per [Study X-40 Decision Charter (Gate 3)](file:///home/kmosoti/Projects/labs/violet/experiments/X-40/decision-charter.md) and [GPT-6.2 Astra Review](file:///home/kmosoti/Projects/labs/violet/experiments/X-40/astra-review.md), Gate 3 (`Study X-43`) is triggered because Gate 1 ([`X-41`](file:///home/kmosoti/Projects/labs/violet/experiments/X-41/result.md)) stopped at Phase 1 (`5/19` greedy / `5/19` 3-draft menu coverage on disjoint compositional rewrite `Split::X41Dev`, `0/14` menu rescue due to `1.5B` single-mode wrong consensus `q = 1`). Study X-43 directly tests whether **same-initialization online RLOO + Continual Prompt Replay** (`arXiv:2402.14740`, `arXiv:2608.18574`) using **exact binary `{0.0, 1.0}` quotient verification reward** outperforms a **matched-initialization, matched-data, matched-verifier-budget Refreshed SFT + Contrastive + Verifier-Selected SFT** baseline on `Qwen2.5-Coder-1.5B`, without legacy forgetting and strictly inside `fedora-blade`'s `3,584 MiB` CUDA `dmem` inference cap (`0 B` retained VRAM).

## 2. Registered Code, Dataset, Binary & Budget Lock

- **Pre-training Git commit:** `19ad4e2a1450ebf945d9a6b60b6b80e472ed1b57` (pure Rust `1.100.0`, edition `2024`, `#![forbid(unsafe_code)]`, `<= 350` LOC/file across `153` `.rs` files verified by `xtask verify-boundaries`, zero Python research code).
- **Diversified `Split::Train` v3 dataset:** `/data/violet/x43-runs/train_flywheel_v3.json`
  - `sha256`: `af96d7064b637fda9c444c76852751d0c16cbf70c23cead82661e8b34608d83c`
  - Live Z3 + Varisat `Witness`-verified export receipt: `/data/violet/x43-runs/cpu-export-flywheel-v3-r5.json`
  - Composition (`N = 1,536`, `train-4000..train-5535`): `512` stratified replay clusters from `Split::Train` v2 across all 5 legacy strata + `896` fresh 16-family compositional Boolean/interval algebra rewrites with independent phrasing + `64` compositional contradictions + `64` compositional ambiguities (`8,311` contrastive pairs, `1,723` live gate-repair pairs).
  - Strict zero-leakage audit: `overlap(dev + x41_dev) = (id: 0, prose: 0)`, `overlap(confirm + x41_confirm) = (id: 0, prose: 0)`.
  - Uploaded strictly to private `kmosoti/colab-weights` (`violet/x43/train_flywheel_v3.json`, HF commit `7bf78dd52ab06d3af82b4e928aac7e577b01a370`). Zero `dev` or `confirm` data ever leaves `fedora-blade`.
- **Prebuilt Colab H100 (`sm_90`) pure-Rust trainer (`0 CU` rootless `youki` CUDA 13.0 cross-build):**
  - Binary: `/data/violet/x43-runs/bin/leonardo-colab-train-sm90` (`63.55 MiB`, `GLIBC=2.39`, `GLIBCXX=3.4.32`, `CXXABI=1.3.9`)
  - `sha256`: `247cd512c6634c54f9ab11bf6e94fca61269f6abf015d000fed183a143ce25e9`
  - Build receipt: `/data/violet/x43-runs/cpu-colab-build-sm90.json` (`0 CU`)
  - Private HF stage: `kmosoti/colab-weights:violet/x43/bin/leonardo-colab-train-sm90` (HF commit `487921d45eefddb859c72cf16c68f7a20bb9ad6d`)
- **Base incumbent initialization:** `x39-15b-full` BF16 merged weights (`sha256=0b9dd25710f01ffb0468a9537b641e4b54cee5d05de2d8d9608f51cc698e976c`) in private `kmosoti/colab-weights:violet/x39/qwen15b-full-merged/`.
- **Colab budget ceiling & hygiene:** User-approved ceiling `<= 100.00 CU` (projected `~4–12 CU` on a single `H100` session; fallback `A100` `sm_80` only if `H100` unavailable). Zero training on `fedora-blade`. Immediate `colab stop` and verified `Active assignments: 0`, `Usage rate: 0.00/hr` immediately post-training.

## 3. Experimental Arms & Matched Compute / Verifier Parity

To guarantee a fair, high-signal comparison where online RLOO has non-degenerate within-group reward variance (`0 < pass@K < 1`) and both arms share identical initialization, prompt order, replay mix, rollout count, and verifier budget:

1. **Stage 0 — Shared Initialization (`theta_0`, `x43-theta0-sft1`):**
   - Start from incumbent `x39-15b-full` (`violet/x39/qwen15b-full-merged`).
   - Run 1 epoch lightweight SFT-only (`--mode sft-contrastive --epochs 1 --contrastive-weight 0.0 --max-repairs-per-epoch 0 --lora-r 16 --lora-alpha 32 --lora-start-layer 0 --lr 1.0e-4 --lr-min 2.0e-5 --grad-accum 8 --seed 43`) on `train_flywheel_v3.json` (`1,536` prompts) and merge BF16 weights to `/tmp/x43-theta0`.
2. **Throughput & Reward-Variance Probe (32 prompts):**
   - Run a 32-prompt RLOO diagnostic probe from `/tmp/x43-theta0` (`--rollout-k 4 --rollout-temp 0.8 --rollout-top-p 0.95 --max-new-tokens 140`) to verify wall-time `ms/prompt` and non-zero `mixed_groups` (`0 < pass@4 < 1`). If full `1,536` prompts would exceed a single ~25-minute pass, both Arm 1 and Arm 2 use the exact same symmetric `--max-prompts-per-epoch` cap; otherwise both run all `1,536` prompts (`6,144` verifier calls each).
3. **Arm 1 — Matched Baseline (`x43-arm1-verifier-sft`):**
   - Start from `--local-base-dir /tmp/x43-theta0`.
   - `--mode verifier-sft --epochs 1 --rollout-k 4 --rollout-temp 0.8 --rollout-top-p 0.95 --max-new-tokens 140 --lora-r 16 --lora-alpha 32 --lora-start-layer 0 --lr 1.0e-4 --lr-min 1.0e-5 --grad-accum 8 --contrastive-weight 0.25 --margin-beta 2.0 --margin-gamma 0.35 --seed 4301`.
   - Uses identical `K=4` online rollouts and exact quotient verifier calls to select verified-correct online solutions (falling back to gold) plus real online verifier-rejected failure negatives (falling back to curated dataset negatives) for Refreshed SFT + Contrastive updates.
4. **Arm 2 — Challenger (`x43-arm2-rloo`):**
   - Start from `--local-base-dir /tmp/x43-theta0`.
   - `--mode rloo --epochs 1 --rollout-k 4 --rollout-temp 0.8 --rollout-top-p 0.95 --max-new-tokens 140 --lora-r 16 --lora-alpha 32 --lora-start-layer 0 --lr 1.0e-4 --lr-min 1.0e-5 --grad-accum 8 --seed 4301`.
   - Uses exact binary `{0.0, 1.0}` terminal quotient verification reward (domain validity, non-vacuity, exact semantic equivalence `pre => rule_dnf`, canonical empty controls; zero heuristic `-0.25/-0.80` reward shaping) with Leave-One-Out baseline `A_i = r_i - (sum_r - r_i)/(K - 1)` over mixed-reward groups (`0 < sum_r < K`).
5. **Exact Verifier Equivalence Guarantee:**
   - In-process exact interval-partition quotient verifier (`crates/leonardo-colab-train/src/reward.rs`) evaluates the exact finite product domain `D(u)` (98,908,896 states collapsed to exact cartesian partition intervals); final `fedora-blade` scoring uses authoritative live Z3 4.16.0 + Varisat 0.2.2 (`leonardo-verify`) with separate error accounting (`timeout`, `malformed`, `wrong_admission`, `abstention`).

## 4. Local `fedora-blade` Quantization, Dev Screening, Nomination & Sealed Confirm

1. **Deterministic CPU Packaging (`0 CU`):** Pull merged BF16 checkpoints (`theta0`, `arm1`, `arm2`) from private `kmosoti/colab-weights` and quantize locally on CPU via `mistralrs quantize --cpu --isq q8_0 --seed 42` (`197/197` layers `q8_0`, `0` fallbacks).
2. **Blade GPU Evaluation Envelope:** Serve via `workflow/gpu_worker.py` under current-boot `X-00` (`hard_mib = 3,584 MiB`, `device_layers = ["0:28"]`, `dtype = "f32"`, `paged_attn = "off"`, `0 B` retained VRAM, `constrained` + `witness`, `K = 1` greedy).
3. **Dev Screening & Frozen Pre-Confirm Nomination:**
   - Screen `theta0`, `arm1`, and `arm2` on legacy `Split::Dev` (`N = 64`) and disjoint unseen `Split::X41Dev` (`N = 31`: `19` primary rewrites + `12` controls).
   - Freeze `/data/violet/x43-runs/x43_confirm_nomination.json` before running any sealed confirm evaluation.
4. **Untouched Sealed Confirm Evaluation (`zero prior prose inspection`):**
   - Evaluate BOTH `arm1` (strongest matched supervised baseline) and `arm2` (RLOO challenger), plus `theta0` if it exceeds `arm1` on `dev`, on:
     - Untouched sealed `/data/violet/x41-runs/prompts_x41_confirm.json` (`N = 120`: `96` primary rewrite roots + `24` controls, `sha256=9872501c1d1f41cb32b0ec81c34c78fc42e6feccdc80bcd87334368a127ad00e`), and
     - Untouched sealed legacy `/data/violet/x35-runs/prompts_confirm.json` (`N = 64`, `sha256=3d5caa52...`) for legacy regression audit.

## 5. Preregistered Gate 3 Promotion & Stopping Criteria

1. **RLOO Promotion Gate (Arm 2 vs. Strongest Matched Supervised Baseline `max(arm1, theta0)`):**
   - `>= +5.0 pp` paired gain on `X41Confirm` (`96` primary rewrite roots) with exact one-sided binomial sign test `p < 0.05`.
   - `<= 1.0 pp` legacy prior-stratum loss (`0` net losses on `16`-item legacy `Split::Dev` and `Confirm` strata).
   - `0` new control failures across `X41Confirm` (`24` controls) and legacy `Confirm` (`20` controls), and no increase in wrong admissions vs. incumbent/matched baseline.
   - `fedora-blade` Q8_0 UQFF verification (`<= 3,584 MiB` peak CUDA VRAM, `0 B` retained VRAM, warm `p95 <= 10,000 ms`).
2. **Scoped Supervised Fallback / Incumbent Upgrade Rule:**
   - If `Arm 2 (RLOO)` does **not** beat `Arm 1 (Verifier-SFT + Contrastive)` by `>= +5.0 pp` (`p < 0.05`), **do NOT promote RLOO** (RLOO hypothesis refuted/tied -> Gate 3 RLOO stop).
   - Separately report paired comparison of the winning X-43 `1.5B` checkpoint against incumbent `x39-15b-full` on `X41Confirm` (`N = 120`) and legacy `Confirm` (`N = 64`) to document whether diversified `Split::Train` v3 + Verifier-SFT itself lifts `1.5B` rewrite coverage without requiring online RL or `7B` distillation.
