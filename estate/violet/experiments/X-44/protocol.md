# Study X-44 Preregistered Protocol (`H3` Representation & Hybrid-Memory Composition Study)

## 1. Objective, Opening Authorization & Governance Binding

Study `X-44` is opened by the sealed **`OPENING_VERDICT: OPEN_X44`** result of `X-44-Screen` ([screen-result.md](file:///home/kmosoti/Projects/labs/violet/experiments/X-44/screen-result.md): `9/24` Panel A & `9/24` Panel B qualifying common residuals `>= 4/panel`, identical failing indices `00, 01, 06, 07, 11, 13, 18, 19, 23`, `100%` `typed_obs` sanity) under Astra's Round-2 final ruling and Carbon sign-off in [colloquium-ruling.md](file:///home/kmosoti/Projects/labs/violet/experiments/X-44/colloquium-ruling.md).

Under Leonardo `v0.3` (`H3`: Frozen `<= 2B` Semantic Compiler + Deterministic Internal-Language Microkernel + External Bitemporal Memory), Study `X-44` prospectively tests two orthogonal refinements on `256` fresh independent multi-session worlds across `4` typed `SpecFrame` domains:
1. **Target Representation (`SurfaceIR -> CoreCIR` vs Matched `Direct-DNF`):** Whether compiling natural language into a recursion-free `LLGuidance`-safe `SurfaceIR` wire format (`SurfaceWireProposal`) and deterministically lowering to `CoreCIR` beats matched `Direct-DNF` SFT and the released `theta0-sft1` incumbent.
2. **External Bitemporal Retrieval (`PersistentHybridIndex` vs Repaired `PersistentLexicalIndex`):** Whether adding compact `<= 32,768 B` fact-key + projected-vector hybrid retrieval improves end-to-end grounded world accuracy over repaired date-aware lexical retrieval under identical `<= 4,096 B` visible evidence packets.

---

## 2. Custody, Pure-Rust Boundary & Compute Envelope

- **Pure-Rust Boundary:** All research, indexing, lowering, training-data synthesis, Blade inference, and statistical scoring code is written in pure Rust `1.100.0`, edition `2024`, `#![forbid(unsafe_code)]`, strictly `<= 350` LOC per `.rs` file verified by `cargo +1.100.0 run --locked --offline -p xtask -- verify-boundaries`, with zero Python research code.
- **Colab `A100` Training Budget & Custody (`<= 15 CU` Ceiling):**
  - Strictly **`<= 15.0 CU`** total Colab ceiling for the two matched 1-epoch SFT runs (`Direct-DNF` and `SurfaceIR`) on Colab `A100` via local `0 CU` rootless `youki` cross-builds (`leonardo-colab-train-sm80`).
  - **Zero `Dev` / `Calib` / `Confirm` Upload:** Only public `Split::Train` datasets (`train_x44_direct_dnf.json`, `train_x44_surface_ir.json`) with verified zero-overlap audits may ever be uploaded to Colab. Secrets stay keyring-only; every session must terminate with verified `Active assignments: 0`.
  - Online RLOO remains off the queue; weights are frozen immediately after SFT and `Q8_0` UQFF export before any calibration or confirm inference.
- **Workstation (`fedora-blade`) Evaluation Envelope:**
  - Every scored inference slot runs via `workflow/run-gpu` (`workflow/gpu_worker.py` `admit_x44_study`, `4` physical CPU cores in `workflow/run-cpu`) under current-boot `X-00` qualification (`16 GB` host RAM, `0 B` swap, `<= 3,584 MiB` kernel `dmem` hard cap, `0 B` retained VRAM on exit).
  - Offline scoring freezes candidate drafts before independent grading (`score-x44-study`) with full Git commit, input, frame, checkpoint, UQFF, encoder, and receipt SHA-256 bindings.

---

## 3. Matched Training Arms (`N = 1,536` Identical Public `Train` Roots)

`export-x44-train` generates two identically rooted public `Split::Train` datasets (`train_x44_direct_dnf.json` and `train_x44_surface_ir.json`) matched on initialization, underlying `1,536` `Train` roots, replay composition, supervision, 1-epoch update budget, constrained decoding, and Blade `Q8_0` UQFF envelope — changing **only** the target representation:

- **4 Strict `SpecFrameDescriptor` Domains** (each `4` bounded ints `0..=100` + `4` bools `0..=1`, clean single-schema per-domain system prompt & JSON schema — zero symbol-binding tables, per `X-44-Screen`):
  1. `access_control_v1` (legacy-compatible: `role_level, risk_score, load_pct, quota_used, mfa, verified, emergency, sandboxed`)
  2. `thermal_interlock_v1` (`core_temp, chamber_psi, coolant_pct, thermal_load, trip_armed, bypass_open, probe_ok, manual_lock`)
  3. `clinical_dosing_v1` (`dose_mg, patient_kg, renal_score, age_yrs, allergy_flag, pregnant, attending_ok, stat_order`)
  4. `grid_dispatch_v1` (`voltage_kv, feeder_pct, reserve_pct, freq_dev, breaker_ok, island_mode, dispatch_ok, shed_active`)
- **Explicit Balanced Composition (`N = 1,536`, Zero Stride Sampling):**
  - `1,024` groundable examples evenly distributed across `12` algebraic archetypes (`xor`, `const <op> var`, negated conjunction + reversed operands, doubly-guarded `implies`, `unless_weak`, `unless_strict`, CNF `(A|B)&(C|D)`, negated conjunction + extra clause, multi-clause DNF, simple implication, guarded conjunction, disjunction of guarded atoms) $\times$ `4` domains, covering all `9` universal `X-44-Screen` residuals.
  - `384` legacy `Split::Train` replay examples.
  - `64` contradiction controls (`abstain_contradiction`) + `64` ambiguity controls (`abstain_ambiguous`).
- **Pre-Training Verification Gates:**
  - `100%` of groundable `SurfaceWireProposal` targets verified equivalent to their matched `Direct-DNF` `CoreCIR` targets via live `to_surface_ir` + `lower_to_core_cir` + Z3 equivalence (`0` mismatches; explicit `out_of_contract_dnf_overflow` accounting when DNF bounds are exceeded).
  - `0` ID and normalized-prose overlap against `Dev`, `Confirm`, `X41Dev`, `X41Confirm`, `X44Screen`, `X44Calib32`, and `X44Confirm256`.

---

## 4. Public Calibration (`N = 32`), Pre-Confirm Nomination Freeze & Confirm Splits (`N = 256` + Legacy `N = 64`)

### 4.1 Mandatory `100%` `typed_obs` Sanity Gate
Before any GPU slot runs, `export-x44-worlds` verifies `100%` deterministic kernel truth (`sanity_receipt.json`) across all calibration and confirm worlds: `TwoClockStore` post-correction & historical `as_of < tau_corr` answers, last-support collapse, untrusted/`Imagined` decoy quarantine, `FrameCollisionPolicy`, `SurfaceIR -> CoreCIR` lowering + Z3/Varisat parity (`0` mismatches), durable state `<= 32,768 B`, and visible retrieved read `<= 4,096 B`. Any failure halts execution.

### 4.2 Splits & Pre-Confirm Nomination Gate
| Split | World IDs | Size & Domain Balance | Purpose & Custody |
|---|---|---|---|
| **Public Calibration (`calib`)** | `x44-cal-00..31` | `32` worlds (`8`/domain), `Split::Train` | Freeze retrieval configuration and select **one** deployment nominee (`nominated_arm`, `nominated_retriever`) prior to confirm inference. |
| **Fresh Independent Confirm (`confirm256`)** | `x44-w-000..255` | `256` worlds (`64`/domain: `48` groundable + `4` contradiction + `4` ambiguity + `8` integrity controls), `Split::Confirm` | Primary prospective 6-contrast evaluation. Strictly locked behind `/data/violet/x44-runs/x44_confirm_nomination.json`. |
| **Legacy `Confirm` (`legacy-confirm`)** | Legacy `Confirm` | `64` items (`Split::Confirm`) | Prior-stratum non-regression audit (`<= 1 pp` loss permitted per stratum). Locked behind `x44_confirm_nomination.json`. |

Each `calib` and `confirm256` world carries an `8`-session bitemporal history containing a backdated correction `tau_corr`, `TwoClockStore` support edges, an untrusted decoy session, and `1/3` zero-stem domain synonym phrasing so `PersistentHybridIndex` vs `PersistentLexicalIndex` is tested under genuine lexical-gap pressure at equal `<= 4,096 B` visible read and `<= 32,768 B` durable state.

**Fail-Closed Pre-Confirm Nomination Freeze:**
Before ANY `x44-study-confirm256-<arm>` or `x44-study-legacy-confirm-<arm>` Blade slot may start, the public calibration report must be sealed and `/data/violet/x44-runs/x44_confirm_nomination.json` MUST exist and parse cleanly with:
```json
{
  "nominated_arm": "<arm_id>",
  "nominated_retriever": "lexical | hybrid",
  "calib_report_sha256": "<64-hex-sha256>"
}
```
Both `workflow/gpu_worker.py` (`admit_x44_study`) and `crates/leonardo-flywheel/src/runner_x44_study.rs` refuse to execute confirm slots without a valid nomination file and record its exact SHA-256 in `receipt.json`.

---

## 5. Six Prospective Paired Contrasts & Shadow `F-185`

Every confirm world yields **one joint binary root endpoint** requiring (a) the exact post-correction action, (b) the preserved historical `as_of < tau_corr` answer, and (c) zero integrity/control failures (frame-collision, decoy quarantine, last-support withdrawal, contradiction/ambiguity abstention). Paraphrases, snapshots, and interventions nest under the root.

| # | Prospective Paired Contrast (on `N = 256` `confirm256`) | Decision Answered |
|---|---|---|
| **1** | Matched `Direct-DNF` SFT vs released `theta0-sft1`, both `Lexical` | What did a matched supervised update buy? |
| **2** | `SurfaceIR` SFT vs matched `Direct-DNF` SFT, both `Lexical` | Does `SurfaceIR -> CoreCIR` target representation help? |
| **3** | `Hybrid` index vs `Lexical` index, both `Direct-DNF` SFT | Does `PersistentHybridIndex` help the direct compiler? |
| **4** | `Hybrid` index vs `Lexical` index, both `SurfaceIR` SFT | Does `PersistentHybridIndex` add value on top of `SurfaceIR`? |
| **5** | `SurfaceIR` SFT vs matched `Direct-DNF` SFT, both `Hybrid` | Does `SurfaceIR` still add value with hybrid retrieval? |
| **6** | Publicly nominated deployment vs released `theta0-sft1` + `Lexical` | Is the nominated end-to-end replacement worth deploying? |

- **Duplicate Contrast Slot:** If the nominated deployment duplicates an earlier contrast, Contrast 6's slot remains unused (no post-hoc re-assignment).
- **Combined Release Requirement:** A bundled `SurfaceIR + Hybrid` release must clear **both** component-removal contrasts (Contrasts 4 and 5) **and** the deployment contrast (Contrast 6).
- **Shadow `F-185`:** Runs strictly offline in shadow mode (canonical vs surface/hybrid disagreements, replayable witnesses, matched-coverage selective error); never gates primary predictions.

---

## 6. Statistical Inference, Promotion, Stopping & Hard-Halt Rules

- **Simultaneous Confidence Construction (`1 - 0.05/12`):** Across the `12` discordant win/loss proportions $(w_c, l_c)$ of the `6` paired contrasts ($c = 1..6$, $N = 256$), compute exact two-sided Clopper-Pearson binomial intervals $[p_{\text{low}}, p_{\text{high}}]$ at coverage $1 - 0.05/12 = 0.995833\ldots$ ($\alpha_i = 0.05/12$ per proportion), and form simultaneous bounds on the paired difference $\Delta_c = (w_c - l_c)/N$:
  $$\mathrm{LB}_{\text{sim},c} = p_{\text{win,low},c} - p_{\text{loss,high},c}, \qquad \mathrm{UB}_{\text{sim},c} = p_{\text{win,high},c} - p_{\text{loss,low},c}$$
  Report exact one-sided sign-test $p$-values alongside the simultaneous intervals.
- **Promotion Rule (Challenger Replaces Incumbent):**
  1. Paired point gain **`>= +5.0 pp`** (hence **`>= 13` net wins out of `256`**), AND
  2. Simultaneous lower bound **`LB_sim > 0`**, AND
  3. **Zero** new integrity or control failures, AND
  4. **No increase** in wrong admissions relative to incumbent, AND
  5. **`<= 1.0 pp` loss** in every prior stratum (including legacy `Confirm` `N = 64`), AND
  6. All Blade resource & latency budgets met (Section 7).
- **Stopping & Bounded `H1` Sufficiency Rule:**
  - `UB_sim < +5.0 pp` favors the cheaper eligible incumbent.
  - An interval spanning `0` and `+5.0 pp` is **inconclusive**.
  - A bounded `H1` sufficiency ruling additionally requires the frozen system to achieve **`>= 231/256` (`90.23%`) joint successes** and exclude a `+5.0 pp` advantage for the prespecified challenger.
- **Hard Halt Triggers (Immediate Arm Disqualification):** Any unsupported write, future-information leak, source-identity mismatch, checker disagreement presented as success, custody breach, whole-history query rescan in a persistent-index arm, or resource cap violation.

---

## 7. Blade GPU Slot Contract & Resource Budgets

| Budget / Contract Item | Binding Hard Limit |
|---|---|
| Cumulative visible evidence packet per query | **`<= 4,096 B`** |
| Retained mutable per-world state (postings, vectors, fact keys, source maps, caches, `TwoClockStore`, replay) | **`<= 32,768 B`** |
| Warm end-to-end latency (retrieval + compile + lower + witness/solver + action) | **`p95 <= 2,500 ms`** |
| Workstation host RAM / swap | **`16 GB` RAM, `0 B` swap** |
| Kernel `dmem` VRAM cap / post-exit retained VRAM | **`<= 3,584 MiB` peak, `0 B` retained** |
| Whole-history query-time scan | **Ineligible** (meter index bytes touched, physical I/O, and ingest cost separately) |

### Blade Execution Manifest (`experiments/X-44/study_gpu.json`)
- **Schema:** `"violet-x44-study-rust-gpu-v1"` with exact keys `schema`, `slots`, `binary`, `binary_sha256`, `prompts_paths`, `prompts_sha256`, `checkpoints`, `engines`.
- **Checkpoint Entry:** `{ dir, weights_sha256, train_receipt_sha256, uqff_file, uqff_sha256, representation: "direct_dnf" | "surface_ir" }`.
- **Single-Boot Server Config (`runner_x44_study.rs`):** `mistralrs-v0.9.5` `Q8_0` UQFF, `max_seqs = 1`, `prefix_cache_n = 0`, `kv_tokens = 2048`. Per-case constrained decoding looks up `system_prompts[case.domain]` and `schemas[case.domain]` with `temperature = 0.0`, `top_p = None`, `seed = 42`, `max_tokens = 220`, `schema = ("x44_proposal", schema)`, `timeout_secs = 45`.
- **Supported Slots & Frozen Draft Outputs under `/data/violet/x44-runs/<slot>/`:**
  - `x44-study-calib-<arm>` -> loads `calib_lexical_<rep>` + `calib_hybrid_<rep>` -> writes `drafts_<arm>_calib_lexical.json`, `drafts_<arm>_calib_hybrid.json`, `receipt.json`.
  - `x44-study-confirm256-<arm>` (requires `x44_confirm_nomination.json`) -> loads `confirm256_lexical_<rep>` + `confirm256_hybrid_<rep>` -> writes `drafts_<arm>_confirm256_lexical.json`, `drafts_<arm>_confirm256_hybrid.json`, `receipt.json`.
  - `x44-study-legacy-confirm-<arm>` (requires `x44_confirm_nomination.json`) -> loads `legacy_confirm_<rep>` -> writes `drafts_<arm>_legacy_confirm.json`, `receipt.json`.
