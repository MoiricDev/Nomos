# Study X-46b Protocol: Zero-CU Pre-Flight Staging, Real-Weight Integration, Gate Calibration & Blade Rehearsal

**State:** `in_progress` (prerequisites: `["X-46"]`)  
**Compute Budget:** Strictly **`0.00 CU`** (local `fedora-blade` CPU/CUDA + offline verification only). Study **X-47** remains `waiting` until ALL `G1–G10` gates pass.

---

## 1. Objective & Custody Boundaries

Study X-46b bridges the architectural prototype in [Study X-46](../X-46/result.md) and the full `<= 3.50 CU` Option C training dispatch in [Study X-47](../X-47/protocol.md) without spending any Colab CU:
1. Stage real Hugging Face weights (`ModernBERT-base` 149M F32 + `Qwen2.5-Coder-1.5B-Instruct` BF16) cleanly on local disk (never committed to git/jj or logged with credentials).
2. Stage `ARC-AGI-1/2` (plus probe `cais/hle`) into physically separated `candidate/` vs `0700 grader/` directories (`never` under `aporia/`, `never` reading `aporia/evaluation/*`).
3. Generate & seal `N = 1,024` fresh disjoint worlds + `384` fresh `X-17` 1-bit near-miss probes (`100%` `typed_obs` + Z3/Varisat parity), and prove `overlap_audit == 0` across all `24,977` training records.
4. Calibrate mid-Phase-2 dual-monitor early-abort and `P3` non-inferiority thresholds via `100,000`-trajectory Monte Carlo simulation (`<= 5%` FWER).
5. Integrate real-weight Burn/CubeCL inference (`barb-infer`) & Option C trainer (`barb-train`), execute Blade 2-step CUDA rehearsal projecting Colab CU `<= 3.50 CU`, and lock `X-47`/`X-48` protocols.

---

## 2. Qualification Gates (`G1–G10`)

| Gate | Requirement & Artifact | Pass Criterion | Status |
| --- | --- | --- | --- |
| **`G1`** | **Base Weight Staging & SHA-256 Manifest** (`/data/violet/models/v02_base_manifest.json`) | `answerdotai/ModernBERT-base` (`8949b909ec900327062f0ebf497f51aef5e6f0c8`, `model.safetensors` `598,635,032 B`, `137` F32 tensors, sha256 `340ac08b74eef0d7bdec2d7981a6a3d4249bf0e6aab60634b72ad02c2b8023a9`) & `Qwen/Qwen2.5-Coder-1.5B-Instruct` (`2e1fd397ee46e1388853d2af2c993145b0f1098a`, `model.safetensors` `3,087,467,144 B`, `338` BF16 tensors, sha256 `c1b9b30e907950516ba3c646bdf570d8084c25a6410a0cdca80cf04b11bc13a8`) staged (`0.00 CU`). | **Passed** |
| **`G2`** | **Public Benchmark Staging** (`/data/violet/x48-staging/arc/manifest.json`, `/data/violet/x48-staging/hle_staging_receipt.json`) | `ARC-AGI-2` (`f3283f727488ad98fe575ea6a5ac981e4a188e49`, `1,000` train + `120` eval: `116` clean, `4` X-29 exposed) & `ARC-AGI-1` (`399030444e0ab0cc8b4e199870fb20b863846f34`, `400` eval: `396` clean, `4` VSA-exposed, `8` TRM-flagged) split into `candidate/` & `0700 grader/`. `cais/hle` HTTP `403 GatedRepo` logged cleanly without halting `X-46b`. | **Passed** (HLE access pending user approval) |
| **`G3`** | **Full Corpus Overlap & Canary Attestation** (`/data/violet/x46b-runs/custodian_overlap_attestation.json`) | Scan all `24,977` records of `/data/violet/barb-experiences-v0/train_experiences_v0.jsonl` (`b96788db...`) & `train_lease_v1.json` (`88de16d0...`) against excluded X-46 splits, `ARC-AGI-1/2` (`1,138` unique IDs, `9,608` non-trivial grids), `HLE` README canaries (`2` scanned), `Custodian1024` (`[TAG]`-stripped & raw), and `X-17` `384`. Require **`overlap_audit == 0`**. | **Passed (`overlap_audit = 0`)** |
| **`G4`** | **Custodian `N = 1,024` + `384` `X-17` Panel Seal** (`/data/violet/x47-custodian/grader/custodian_seal.json`) | `1,024` fresh disjoint worlds (`256 x 4` domains), `1,024/1,024` bitemporal & retrieval budget (`max_durable_bytes = 6,725 <= 32,768`, `max_visible_read_bytes = 830 <= 4,096`), `848/848` `H46a`/`CompactSir` Z3 + Varisat parity, `48/48` frame-collision transition (`sanity_rate = 1.0`), `384/384` finite-domain `X-17` probes (`192` `equal_bag`), `0/384` Jaccard/Dice. | **Passed** (`seal` `1e32e36b...`) |
| **`G5`** | **Monte Carlo FWER Calibration (`<= 5%`)** (`/data/violet/x46b-runs/gate_simulation_receipt.json`) | `100,000`-trajectory simulation (`seed = 6355765779309146161`): mid-Phase-2 dual-monitor (`2 x N = 128`, `124` tests) threshold **`>= 6` corroborated roots (`4.6875%`)** (`FWER = 0.00863`, Wilson 95% upper `0.009222 <= 0.05`); `P3` (`N = 1,024`, `31` transitions) **`delta_acc = 0.014`**, **`delta_margin = 0.009`** (joint `FWER = 0.01158`, Wilson 95% upper `0.012262 <= 0.05`). | **Passed** |
| **`G6`** | **Real-Weight `barb-codec` / `barb-infer` Engine Parity & Inference CLI** | Load `ModernBERT-149M` + `Qwen2.5-1.5B` in pure Burn/CubeCL, pass `verify-boundaries` + `verify-parity` + `--prefix-mode {real,zero,shuffled}` + `--eval-prompts` & `--metron-stdio` within `<= 3,072 MiB` VRAM / `0 B` retained. | Pending Wave 2 |
| **`G7`** | **Real-Weight `barb-train` Option C Smoke & Autodiff Invariants** | `ModernBERT-base` `materialize_weights()` before `FrozenTargetEncoder::from_online`; 2-pass `SIGReg` (`M = 128`, `G = 128`) gradient match; update-16 Procrustes anchor (`lambda = 0.25`); Phase 2 AdamW reset, frozen-Qwen prefix-only `L_bridge`, EnergyHead out-of-frame contrast, atomic resumable checkpoints (`barb.x47.train.v1`). | Pending Wave 2 |
| **`G8`** | **`leonardo-flywheel` Native `B0–B6` & `P0–P5` Cascade Harness** | `B0Lexical` (4 domains), `MistralUqff` (`B1–B4`), `MistralSafetensors` (`B5–B6`), `BarbBurnNative` (`v0.2` flags), `Custodian1024`, and `score-x47-cascade` pass unit tests + `xtask verify-boundaries`. | **Passed (Wave 1)** |
| **`G9`** | **Blade 2-Step Real-Weight CUDA Rehearsal & Colab CU Projection** | Execute 2-step real-weight Option C CUDA rehearsal on `fedora-blade` (`<= 3,584 MiB` `dmem`, `0 B` retained VRAM, `0` `compute-sanitizer` errors) and verify projected `X-47` Colab Phase 1 (`64` steps) + Phase 2 (`32` steps) consumption **`<= 3.50 CU`** (`<= 3.20` nominal + `0.30` reserve). | Pending Wave 2 |
| **`G10`** | **Protocol & Cross-Repo Lock (`0.00 CU` Sign-off)** | Wave 1 + Wave 2 workspaces merged & verified (`verify-boundaries`, offline `--locked` tests, `workflow/ledger.json` updated, `X-47/protocol.md` & `X-48/protocol.md` frozen) prior to user Colab authorization. | Partial (Wave 1 complete) |
