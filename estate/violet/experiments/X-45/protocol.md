# Study X-45 Preregistered Protocol (Multi-Session Grounding, Compact `SurfaceIR` v2, Rust Sans-I/O SWE & `Q8_0`-Aware WSP)

## 1. Foundation, Opening Motivation & Sequencing (`D3`)

Study `X-45` builds directly on sealed Study `X-44` (`d8d0498d787c`, [result.md](../X-44/result.md)) and the unanimous Astra (`xhigh`) + Carbon (`high`) Weight-Space Programming (WSP) Feasibility Colloquium ruling (`/data/violet/x45-wsp-colloquium/astra_r2_final.md`, board `#175–#178`).

In `X-44`, 1-epoch clean `Direct-DNF` SFT jumped `+35.55 pp` on `confirm256` (`117/256`, `92W/1L`) and `61/64` on `legacy-confirm`, but left four binding gaps:
1. **Control & Decoy Failures (`21/256`):** `ctrl0 = false` blocked deployment because `X-44` training omitted 8-session decoy/frame-collision packets.
2. **Synonym Retrieval Gap (`-3.12 pp` Hybrid vs. Lexical):** `PersistentHybridIndex` recovered synonyms at the index layer (`100%` sanity) but hurt end-to-end accuracy (`117 -> 109/256`) because the `1.5B` translator had zero visible synonym-alias bindings.
3. **`SurfaceIR` Latency & Generalization Gap:** v1 `SurfaceWireProposal` (`+35%` tokens) missed the `2,500 ms` ceiling (`3,182.1 ms` `p95`, `52/256` at `2.5s` / `57/256` uncensored `10s`) and masked `2 -> 11` control failures behind deadline timeouts.
4. **General Pure-Rust SWE Untested:** No executable repository/protocol engineering task measured whether domain SFT or weight edits preserve general Rust capability.

**Mandatory Sequencing Rule (`D3`):** Stage-1 multi-session decoy/synonym SFT + `0 CU` Rust packet canonicalization & Compact `SurfaceIR` v2 execute **first**. All WSP weight inspection and editing remain deferred until the resulting `Q8_0` Stage-1 candidate is evaluated against the public opening rule (`>= 4/32` reproducible same-mechanism failures across two disjoint `100%`-sanity public `Train` panels, or `ctrl0` failure triggering mechanistic investigation).

---

## 2. Four Preregistered Objectives

1. **Fix Multi-Session Decoy, Frame-Collision & Synonym Mismatch (`packet_norm.rs` + `N = 1,792` Stage-1 `A100` SFT):**
   - **Pure-Rust Packet Normalization (`0 CU`):** `packet_norm.rs` normalizes retrieved `TurnCandidate`s from `PersistentHybridIndex` / `PersistentLexicalIndex` (`<= 32,768 B` durable state, `<= 4,096 B` visible read), strips noisy timestamps/boilerplate, tags `[TRUSTED <auth>]` vs. `[UNTRUSTED <auth/Imagined>]` provenance, and appends `Aliases: syn1=var1, ...` strictly from visible snippet tokens and the public `SpecFrameDescriptor` via `hybrid_proj::extract_concept_ids` (zero hidden oracle).
   - **Matched Stage-1 Training Arms (`N = 1,792` Identical Public `Split::Train` Roots):** `export-x45-train` produces `train_x45_direct_dnf.json` and `train_x45_compact_sir.json` sharing identical roots: `896` 8-session `PersistentHybridIndex` + `packet_norm` worlds (`576` groundable across `12` archetypes with `1/3` zero-stem synonyms, `128` untrusted decoys, `96` frame-collision/ambiguity, `96` contradiction), `384` legacy `Split::Train` replay examples, `256` clean 4-domain hard archetypes, and `256` parameterized Rust Sans-I/O examples derived strictly from `SansIO-Train`. Gates: `100%` Z3 equivalence, `0` overlap across all `9` splits (`Dev`, `Confirm`, `X41Dev`, `X41Confirm`, `X44Screen`, `TrainFit128`, `TrainHoldout128`, `Calib32`, `Confirm256`), and every sequence `<= 960` tokens (`max_seq <= 1024`).

2. **Accelerate `SurfaceIR` Inference via Compact `SurfaceIR` v2 & KV Caching (`p95 <= 2,500 ms` Target):**
   - Replace verbose v1 wire JSON with recursion-free draft-07 `CompactSirProposal` (`compact_wire.rs`, `~65–95` tokens: `s` in `{"g","c","a"}`, `g: Vec<CompactAtom{v,o,x,r}>`, `o` in `{"&","|","!","^","=>","uw","us"}`, `b: Vec<CompactBranch{n,j,a}>`, `maxItems: 4`, integer `0|1` flags, zero `$ref` recursion), verified under `llguidance` across all `4` `SpecFrame` domains with lossless `to_surface_ir -> lower_to_core_cir` Z3 parity.
   - Serve on `fedora-blade` (`mistralrs-v0.9.5` `Q8_0` UQFF, `max_seqs = 1`) with `kv_tokens = 1536` and `prefix_cache_n = 16` (falling back to `prefix_cache_n = 0` only if server startup errors, recording the effective `prefix_cache_n` in `receipt.json`).

3. **Executable Rust Sans-I/O SWE Benchmark (`24` Tasks: `12` Train + `12` Disjoint Holdout):**
   - `sansio_swe.rs` defines `24` pure-Rust `#![forbid(unsafe_code)]` protocol state-machine tasks (`12` `SansIO-Train` `sansio-tr-00..11` + `12` disjoint `SansIO-Holdout` `sansio-ho-00..11`) spanning framing backpressure, EOF drain, epoch fencing, retry backoff cap, TLS handshake readiness, token bucket burst/refill, circuit breaker half-open recovery, sequence reorder window, flow-control credit window, idempotent ack dedup, keepalive idle timeout, and graceful half-close drain.
   - Executed under free-form decoding (`schema = None`, `max_tokens = 384`, `temperature = 0.0`) and graded strictly via `rustc --edition 2024 --test -D warnings` with a `5 s` binary timeout, enforcing `#![forbid(unsafe_code)]` and static purity (zero `std::io`, `std::net`, `std::fs`, `std::process`, `std::thread`, or `tokio`).

4. **Pure-Rust `Q8_0`-Aware WSP Pass & Dual-Control Pilot (`wsp-profile`, `wsp-apply`, `wsp-audit`):**
   - **`wsp-profile`:** Read-only `F32` diagnostic over `W_tuned - W_base` across linear projections (`self_attn.{q,k,v,o}_proj`, `mlp.{gate,up,down}_proj`): Frobenius norm, deterministic (`seed = 42`) top-8 SVD / effective spectral rank, and `32`-weight `Q8_0` simulation (`changed_blocks`, `inflated_blocks`, `max_block_inflation`, `q8_signal_retention`).
   - **`wsp-apply`:** Deterministic seeded operator restricted to allowlisted linear projections supporting per-layer/default delta scaling, `svd_denoise_rank` (`r <= 4`), optional `subspace_donor` (`rank <= 4`), and per-`32`-weight `Q8_0` block-scale clamping (`q8_max_block_inflation <= 1.05`) that caps offending deltas strictly inside inflated blocks so sibling weights are never poisoned; writes `BF16` `model.safetensors`, `train_receipt.json`, and `wsp_receipt.json`.
   - **`wsp-audit`:** Fail-closed check comparing rebuilt `BF16` weights AND rebuilt CPU `Q8_0` `.uqff` against an identity rebuild (`changed_blocks > 0`, `max_block_inflation <= 1.05`, `q8_signal_retention >= 0.50`, `sha256(base_uqff) != sha256(wsp_uqff)`, rollback parent integrity).
   - **Dual-Control Evaluation:** Any WSP candidate fitted on `Train-Fit` (`128`) is evaluated strictly against **both** (a) zero-edit Stage-1 parent + Rust `packet_norm` (`0 CU`) and (b) a matched-rank (`r = 4`) Colab gradient LoRA control trained on identical `Train-Fit` (`train_x45_fit128_*.json`) and compiled to `Q8_0` UQFF, keeping `F-185` policy identical across arms.
   - **WSP Pilot Passing & Hard Kill Criteria:** Requires `>= +7` net wins (`>= +5.0 pp`) and exact one-sided paired `p < 0.05` against **each** control on `Train-Holdout` (`128`), followed by `>= +2W / 0L` on locked `Calib32` (`32`). **Immediate kill** on any `wsp-audit` failure, any clean single-rule loss, any new wrong admission, unsafe control admission on uncensored replay, increased groundable abstentions, rollback failure, or any resource/latency breach.

---

## 3. Dataset Splits, Custody & Pre-Confirm Nomination Gate

| Split | IDs / Scope | Size & Composition | Custody & Role |
|---|---|---|---|
| **`Train-Fit`** (`trainfit`) | `x45-tf-000..127` | `128` worlds (`32`/domain: `20` groundable, `3` contra, `3` ambig, `6` controls), `Split::Train` | WSP diagnostic/fitting split and matched-rank (`r=4`) gradient control (`train_x45_fit128`). |
| **`Train-Holdout`** (`trainholdout`) | `x45-th-000..127` | `128` worlds (`32`/domain, disjoint seed), `Split::Train` | Primary internal WSP vs. dual-control gate; per-item prose withheld from synthesis providers. |
| **`Calib32`** (`calib`) | `x44-cal-00..31` | `32` worlds (`8`/domain), `Split::Train` | Public calibration & nominee selection; per-item prose withheld from synthesis providers. |
| **`Confirm256`** (`confirm256`) | `x44-w-000..255` | `256` worlds (`64`/domain), `Split::Confirm` | Primary prospective confirmation. Locked behind `x45_confirm_nomination.json`. |
| **`Legacy Confirm`** (`legacy-confirm`) | Legacy `Confirm` | `64` items, `Split::Confirm` | Prior-stratum non-regression (`<= 1.0 pp` loss permitted). Locked behind nomination. |
| **`SansIO-Train`** (`sansio-train`) | `sansio-tr-00..11` | `12` tasks, `Split::Train` | Train-side executable Rust Sans-I/O SWE check (source templates for `256` train examples). |
| **`SansIO-Holdout`** (`sansio-holdout`) | `sansio-ho-00..11` | `12` disjoint tasks, `Split::Confirm` | Held-out executable Rust Sans-I/O SWE check. Locked behind `x45_confirm_nomination.json`. |

Before running any GPU slot, `export-x45-eval` verifies `100%` `typed_obs` kernel truth across all `544` worlds (`128 + 128 + 32 + 256`) and `24/24` live `rustc` Sans-I/O gold passes (`sanity_receipt.json`).

**Fail-Closed Pre-Confirm Nomination Gate:**
Before ANY `x45-study-confirm256-<arm>`, `x45-study-legacy-confirm-<arm>`, or `x45-study-sansio-holdout-<arm>` Blade slot may execute, `/data/violet/x45-runs/x45_confirm_nomination.json` MUST exist and pass validation in both `workflow/gpu_worker.py` (`admit_x45_study`) and `runner_x45.rs`, recording `x45_nomination_sha256` in receipts.

---

## 4. Statistical Evaluation & Promotion Criteria

- **Dual Censored + Uncensored Reporting:** `score-x45-study` reports both deadline-enforced (`deadline_ms = 2,500`) and uncensored (`uncensored_ok`, `uncensored_wa`, `uncensored_ctrl`) counts so deadline timeouts cannot hide unsafe control admissions.
- **Paired Inference & Shadow `F-185`:** Compute exact two-sided Clopper–Pearson simultaneous confidence intervals (`1 - 0.05 / (2K)` across `K` prespecified contrasts) and exact one-sided paired sign-test `p`-values; retain `F-185` differential witness checking in shadow mode (`shadow_f185`) with identical policy across compared arms.
- **Deployment Promotion Rule:** Challenger replacement requires `>= +5.0 pp` paired gain (`>= 13/256` net wins) with `LB_sim > 0`, `ctrl0` (zero new control failures), no increase in wrong admissions, `<= 1.0 pp` regression on `Legacy Confirm` (`N = 64`), non-regression on `SansIO-Holdout` (`N = 12`), and compliance with all Blade resource and `p95 <= 2,500 ms` latency limits. Bounded `H1` sufficiency additionally requires `>= 231/256` (`90.23%`) joint successes excluding a `+5.0 pp` challenger edge.

---

## 5. Compute Envelope, Pure-Rust Boundary & Blade Manifest Contract

- **Pure-Rust Boundary:** Rust `1.100.0`, edition `2024`, `#![forbid(unsafe_code)]`, `<= 350` LOC per `.rs` file verified via `cargo +1.100.0 run --locked --offline -p xtask -- verify-boundaries`, zero Python research code.
- **Colab `A100` Cap (`<= 5.0 CU` Total):** Strictly **`<= 5.0 CU`** total across Stage-1 `N = 1,792` SFT and any optional WSP matched-rank control (further bounded by `min(0.7 CU, 2.0 CU - stage1_spend)` for the `r = 4` control when `stage1_spend < 2.0 CU`). Local `0 CU` rootless `youki` cross-builds (`leonardo-colab-train-sm80`), keyring-only secrets, strictly `Split::Train` uploads, and verified `Active assignments: 0` at every teardown.
- **Workstation (`fedora-blade`) Envelope:** Current-boot `X-00` qualification, `16 GB` host RAM, `0 B` swap, `<= 3,584 MiB` kernel `dmem` hard cap, `0 B` retained VRAM on exit, `4` physical CPU cores (`workflow/run-cpu` + `workflow/gpu_worker.py`), `<= 4,096 B` visible read/query, `<= 32,768 B` durable state/world, warm `p95 <= 2,500 ms`.
- **Blade Manifest Contract (`experiments/X-45/study_gpu.json`):**
  - **Schema:** `"violet-x45-study-rust-gpu-v1"` with exact keys `schema`, `slots`, `binary`, `binary_sha256`, `prompts_paths`, `prompts_sha256`, `checkpoints`, `engines`.
  - **Checkpoint Entry:** `{ dir, weights_sha256, train_receipt_sha256, uqff_file, uqff_sha256, representation: "direct_dnf" | "compact_sir" }`; `model.safetensors`, `train_receipt.json`, and `uqff_file` digests are verified for every registered checkpoint.
  - **Slot & Prompt Contract (`violet-x45-study-prompts-v1`):** Output root `/data/violet/x45-runs/<slot>/` writing `receipt.json` and `drafts_<arm>_<suffix>.json`:
    - `x45-study-trainfit-<arm>` -> `trainfit_{lexical,hybrid}_<rep>` -> `drafts_<arm>_trainfit_{lexical,hybrid}.json`
    - `x45-study-trainholdout-<arm>` -> `trainholdout_{lexical,hybrid}_<rep>` -> `drafts_<arm>_trainholdout_{lexical,hybrid}.json`
    - `x45-study-calib-<arm>` -> `calib_{lexical,hybrid}_<rep>` -> `drafts_<arm>_calib_{lexical,hybrid}.json`
    - `x45-study-confirm256-<arm>` *(nomination required)* -> `confirm256_{lexical,hybrid}_<rep>` -> `drafts_<arm>_confirm256_{lexical,hybrid}.json`
    - `x45-study-legacy-confirm-<arm>` *(nomination required)* -> `legacy_confirm_<rep>` -> `drafts_<arm>_legacy_confirm.json`
    - `x45-study-sansio-train-<arm>` *(free-form `schema=None, max_tokens=384`)* -> `sansio_train` -> `drafts_<arm>_sansio_train.json`
    - `x45-study-sansio-holdout-<arm>` *(nomination required, free-form `schema=None, max_tokens=384`)* -> `sansio_holdout` -> `drafts_<arm>_sansio_holdout.json`
