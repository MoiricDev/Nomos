# Study X-46 Preregistered Protocol (`0 CU` Pre-Flight, B.A.R.B. V0.2 6-Rung Baselines, Pure `Burn+CubeCL` Qualification & Gate-0)

## 1. Purpose & Motivation

Study `X-46` is the mandatory **`0 CU` engineering, corpus-hygiene, and first-party runtime qualification study** bridging sealed Study `X-45` ([result.md](../X-45/result.md), `e61f3b8f`) to Colab JEPA-Native training (`X-47`, Option C). It closes every structural flaw identified in the Study `X-45` Research Colloquium before allocating any new Colab Compute Units (`Active assignments: 0`).

---

## 2. Four `0 CU` Pre-Flight Engineering & Corpus Fixes (Violet Workspace)

1. **`H46a + unsat` Wire, Boolean Sort Rejection & Unified Prompt Envelope (`crates/leonardo-lexical`):**
   - **`surface_ir/lower.rs` (`confirm-42` Bug Fix):** Reject Boolean ordering comparators (`<`, `<=`, `>`, `>=`) and non-`{0, 1}` constants on `Bool` observables with explicit `LowerOutcome::OutOfContractSortError` prior to DNF expansion.
   - **`surface_ir/h46a_wire.rs`:** Decision-first wire schema (`H46aProposal`: `"s": "sat"|"unsat"|"contradiction"|"abstain"`), combined branch join `"j": "&"|"|"|"!&"|"!|"`, canonical `"<var><op><int>"` atoms enforcing disjoint Int (`<,<=,>,>=,==,!=`) vs. Bool (`==,!=` with `0|1`) regex patterns in recursion-free draft-07 `LLGuidance 1.9.1` schemas (no `$ref`, no `prefixItems`), verified `<= 60` cached Qwen2.5 BPE completion tokens across all `4` `SpecFrame` domains x `12` archetypes + control forms, with SMT-LIB2 `to_smt2_checked` lowering (`false` on `unsat`/`contradiction`/`abstain`).
   - **`x45_study/{eval_export,frames_x45,packet_norm}.rs`:** Eliminate the `DirectDnf` vs. `CompactSir` `legacy_override` prompt asymmetry; all single-turn (`Legacy-Confirm`) and 8-session (`Confirm256`) prompts share `format_unified_rule_envelope` (`[TRUSTED spec_root]` + unified `Frame:` header).

2. **`WSP` Audit Parent & Reconstruction Diagnostics (`crates/leonardo-flywheel/src/wsp/`):**
   - `wsp/audit.rs` (`violet-x46-wsi-audit-v2`) and `wsp/recon.rs` diff candidate checkpoints against the actual **Stage-1 fine-tuned parent `W_stage1`** (`run_wsp_audit_stage1`, resolving `X-45`'s false `W_base` identity churn), pin `donor_weights_sha256` fail-closed across `operator.rs` and `audit.rs`, and compute both `full_reconstruction_error` / `full_reconstruction_rel_error` and `orthogonal_reconstruction_error` / `delta_orthogonal_error` under 32-weight `Q8_0` simulation.

3. **`SansIO-Bench-48` Pure-Rust Coding Holdout (`crates/leonardo-lexical/src/x46_barb/`):**
   - `bench48_01..12.rs` + `sansio_bench48.rs`: `48` freshly authored, structurally distinct, non-templated `#![forbid(unsafe_code)]` pure-Rust Sans-I/O protocol state-machine tasks (`sansio-b48-00..47`) across `12` systems domains (varints/framing, credit/congestion, ARQ/SACK, RPC mux/cancel, Raft/leases, WAL/compaction, WFQ/EDF scheduling, nonce/HKDF/constant-time checks, LRU/TinyLFU caching, telemetry/SPSC rings, circuit breakers/failover, CRDT/Merkle proofs).
   - Verified `0` overlap (`task_id`, `struct_name`, `mechanism`, normalized prompt, domain 5-grams) against `X-45` (`SansIO-Train`, `SansIO-Holdout`, and `256` parameterized `sansio_tr_c` tasks) and `48/48` live offline `rustc --edition 2024 --test -D warnings` gold passes.

4. **Strictly `Split::Train`-Only `kmosoti/barb-experiences` Corpus (`x46_barb/experience_harvest.rs`):**
   - Harvests retained `Split::Train` datasets across `X-02..X-45` (`/data/violet/` and `crates/`), `X-43` Z3+Varisat contrastive pairs, public `/data/violet/wsp-exercism-rust` practice+concept Rust transitions, and programmatic `X-17`-style `1`-bit operator near-miss hard negatives (`<`/`<=`, `>`/`>=`, `==`/`!=`, Bool sort violations, negation/contradiction flips, `±1` deltas) into `/data/violet/barb-experiences-v0/` (`train_experiences_v0.jsonl`, `manifest.json`, `README.md`).
   - Enforces fail-closed cryptographic & 5-gram `overlap_audit == 0` against `Dev`, `X41Dev`, `Confirm`, `X41Confirm`, `X44Screen`, `TrainHoldout128`, `Calib32`, `Confirm256`, `SansIO-Holdout`, `SansIO-Bench-48`, and `X-02 validation/evaluator` before uploading strictly to private HF dataset `kmosoti/barb-experiences`.

---

## 3. First-Party `Burn+CubeCL` Core, `jepa-core`/`jepa-burn` Gate-0 & `L0–L3.5` Verification

Inside `/home/kmosoti/Projects/labs/barb` (`0 CU` local implementation & qualification):

1. **Pure `Burn 0.22.1 + CubeCL 0.11.4` Core Stack (Zero `Candle` in Core `barb-infer` / `barb-train`):**
   - `barb-infer` and `barb-train` execute purely on `Burn 0.22.1 + CubeCL 0.11.4` (CPU `flex`/`ndarray` default + `--features cuda` CubeCL CUDA). Any standalone `Candle 0.11.1` GGUF SLM converter, numerical parity oracle, or Rung 1–3 surface baseline remains isolated strictly in `barb-candle` / external process boundary so latent JEPA/EBM energy minimization ($z_{t+1} = z_t - \eta \nabla_z E(z_t)$) never shares a CUDA context or architecture boundary with `Candle`.
2. **`jepa-core` + `jepa-burn` Gate-0 Spike:**
   - Validate the two-crate Gate-0 design (`jepa-core`: `#![no_std]` Verus-verified fixed-cardinality disjoint masker $M_{\text{ctx}} \cap M_{\text{tgt}} = \emptyset$ + EMA $\tau \in (0,1)$ schedule + bounded energy-relaxation controller with lowest-energy rollback; `jepa-burn`: `FrozenTargetEncoder` + `!target_emb.is_tracked()` / `context_emb.is_tracked()` runtime assertions + 20-step `.detach().require_grad()` flat `device.memory_pool_usage()` test + `f64` finite-difference gradient oracle + fixed-seed `RankMe` collapse probe).
3. **5-Layer Proof & Telemetry Chain (`L0 -> L1 -> L2 -> L3 -> L3.5`):**
   - **`L0` (Kernel Numerical + Sanitizer Gate):** `CubeCL #[cube]` fused kernels (`Q4` GEMV/matmul, EMA, SIGReg, masked gather/scatter, workspace step) verified against pure-Rust `f64` scalar & finite-difference gradient oracles and CUDA `compute-sanitizer` (`memcheck`, `racecheck`, `initcheck`, `synccheck`).
   - **`L1` (`cargo-kani` & `Miri`):** Verification of `unsafe` bitset mask packers, quantization shims, and IEEE-754 `NaN`/`Inf`/subnormal clamping inside $\sqrt{\operatorname{Var}(z) + \epsilon}$.
   - **`L2` (`Verus` `#![no_std]`):** Disjointness ($M_{\text{ctx}} \cap M_{\text{tgt}} = \emptyset$), non-empty targets, in-bounds & bucketed fixed-cardinality CUDA-Graph index buffers, $\tau \in (0,1)$ bounds, deterministic relaxation rollback, and replay slab slot conservation.
   - **`L3` (`Burn 0.22.1` Runtime Invariants):** Zero autodiff tracking on target encoder (`!target_emb.is_tracked()`), active source leaf gradients (`context_emb.is_tracked()`), and **flat `device.memory_pool_usage()`** across `k = 1..32` `.detach().require_grad()` relaxation steps (`0 B` KV growth).
   - **`L3.5` (Empirical Representation Telemetry & CUDA Graph Gate):** Fixed deterministic micro-batch checks enforcing `RankMe` effective-rank floor, per-dimension std-dev floor, bounded off-diagonal covariance norm, EBM true-vs-corrupted energy contrast + finite non-vanishing $\|\nabla_z E(z)\|$, and fixed-cardinality shape bucketing for Burn CUDA Graph capture.
4. **`AcceleratorProfile` Adapter Matrix (Zero Model Geometry Drift):**
   - Model latent geometry (`ModernBERT 149M`, `Perceiver 128x512`, `TRM k=1..32`, `Titans <= 32 MiB`) stays **hardware-invariant** across every device to eliminate `X-40`-style `O(512)` coordinate rotation drift. Hardware differences bind cleanly via execution/kernel `AcceleratorProfile` implementations:
     - **Colab `T4` (`sm_75`, 16 GB):** `FP16 + FP32` compute path (no native `BF16` tensor cores), smaller SM tile shapes, micro-batch `SIGReg` sufficient-statistics accumulation.
     - **Colab `L4` (`sm_89`, 24 GB) / `A100` (`sm_80`, 40 GB) / `H100` (`sm_90`, 80 GB) / `G4` (`sm_120`):** Native `BF16` mixed precision + CUDA Graph fixed-cardinality shape buckets.
     - **Colab `TPU` (`v5e1`/`v6e1`):** Explicitly marked **out of scope** for `Burn+CubeCL` (`CubeCL` targets CUDA/SPIR-V/WGPU, not XLA/PjRt).
     - **Edge Qualification (`Fedora Blade` `RTX 3060 6 GB` / `3,584 MiB dmem` & `Dell G15` `RTX 3050 Ti 4 GB`):** Enforce `M_peak <= 3,072 MiB` (`2,584 MiB` target, `Q4` weights + `<= 112 MiB` 4K FP16 GQA KV ring), host `VmRSS <= 3,584 MiB`, `0 B` retained VRAM on exit, and non-blocking G15 reachability probe (`olo-g15-fedora`).

---

## 4. `0 CU` 6-Rung Evaluation Ladder & Gate to Open `X-47`

`X-46` evaluates all 6 local rungs on held-out public/internal benchmarks (`Confirm256`, `Legacy-Confirm`, `SansIO-Holdout`, `SansIO-Bench-48`) strictly after pre-flight parity checks (`Candle` vs `Burn+CubeCL` forward equivalence within tolerance, `M_peak <= 3,072 MiB`, `0 B` KV growth `k=1` vs `k=32`, `Titans` `-4.3595` contractive test, `L0–L3.5` checks):
1. **Rung 1 (`qwen-alone`):** Baseline Qwen2.5-Coder-1.5B zero-scaffold.
2. **Rung 2 (`qwen-tools`):** With `packet_norm` + `PersistentHybridIndex` + `rustc` loop.
3. **Rung 3 (`qwen-symbolic`):** Rung 2 + `H46a` `LLGuidance` mask + Z3 + `F-185` shadow witness.
4. **Rung 4 (`barb-gen1-infer`):** First-party `Burn+CubeCL` latent scaffold (`Perceiver 128x512` + `TRM` + `EnergyHead` + Gen-1 codec boundary).
5. **Rung 5 (`barb-gen2-ready`):** Soft-prefix `32 x 1536` KV-ring plumbing parity smoke prior to `X-47` training.
6. **Rung 6 (`x45-parent-ref`):** Sealed `X-45` parent anchor for matched cost/accuracy accounting (`CU`, `p95 <= 2,500 ms`, `wrong_admissions`, `ctrl0`, `M_peak <= 3,072 MiB`).

**Promotion / Open-X47 Gate (`0 CU` Required Before Colab Allocation):**
`X-47` (`state: "waiting"`) unlocks ONLY when: (1) `kmosoti/barb` and `kmosoti/barb-experiences` pass custody & `overlap_audit == 0`; (2) `Burn+CubeCL` passes `Candle` differential parity, `L0–L3.5` invariants, `AcceleratorProfile` matrix (`T4/L4/A100/G4/Blade/G15`), and `M_peak <= 3,072 MiB` on `fedora-blade`; and (3) all 6 Violet verification checks (`cargo test`, `knowledge/build.py --check`, `xtask atlas`, `verify-boundaries`, `kb_audit_cwd`) pass with `Active assignments: 0`.
