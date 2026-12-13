# Study X-50 Protocol: Stateful Conversational/Tool JEPA Brain & Staged Library-Translator Bakeoff on Google Colab

**State:** `ready` (prerequisites: `["X-46b", "X-47"]`; revamped post-`X-47` `v5` closeout at `0.00 CU`)  
**Downstream Unlocks:** Stage 2 **`X-49`** (`Q-B.A.R.B.` Real-Valued MPS Multi-Hypothesis Belief State) -> Stage 3 **`X-48`** (`ARC-AGI-1/2`, text-only `HLE`, and Held-Out Stateful Multi-Turn Benchmarks)  
**Hard Engineering & Compute Envelope:** Pure Rust `1.100.0` Ed. 2024 (`#![forbid(unsafe_code)]`, `<= 350` LOC/file, strict `cudarc` isolation), local deployment `<= 3,072 MiB` peak app VRAM (`<= 3,584 MiB` `fedora-blade` `dmem`/RSS, `0 B` swap, `0 B` retained VRAM, `0 B` recurrent KV growth `k=1..32`), `Split::Train`-only cloud custody (`overlap_audit == 0`), and staged Google Colab ceiling **`<= 33.00 CU` across all Stage-1 gates** (`<= 123.00 CU` worst-case across Stage 1 + Stage 2).

---

The [Colab launch protocol](launch-protocol.md) registers the T1/T2 campaign, including a conditional continuation allocation and a 200 CU campaign ceiling. The original per-stage limits below apply to the pilots and full runs.

## 1. Architectural Shift: The Library Model as a Pure Bidirectional Translator Around a Stateful JEPA Brain

[Study X-47 Result](../X-47/result.md) proved that `B.A.R.B.` `v5` runs cleanly inside `1,768.0 MiB` VRAM (`0 B` KV growth, `0 MiB` retained) and carries genuine contradiction signal in `W_K` (`3/3` vs `1/3` UNSAT on `public_h46a_6.json`, `prefix_5way` `0.1411` vs `1.1801`), **but fails to lift open multi-turn reasoning (`0/6` scenarios on `real_conversations_v1.json`)** because:
1. `BarbEngine` injected `W_K` only as `16` Layer-0 prefix tokens (`tanh(gate)=0.0350`), leaving `GatedWorkspaceCrossAttn` (`Gen-3`) unwired while `28` frozen `1.5B` AR layers reverted to weak token priors.
2. `W_K` and `TitansFastMemory` were reset statelessly every turn (`titans.revision() == 0` in `barb-infer`).
3. Conversational turns (`eval_chat.rs`) bypassed `EnergyHead` halting (`Continue`/`HaltAndVerify`/`Clarify`/`Escalate`) and `Metron` (`Z3`/`Varisat`/`rustc`) symbolic verification.
4. Phase-2 trained on narrow single-turn `H46a` templates rather than multi-turn latent state transitions, speech acts, and typed tool/IR actions.

### Core Design Principle of Revamped `X-50`
> **Intelligence, dialogue state, constraint tracking, and tool/verification decisions belong strictly inside the Stateful JEPA Brain + `Metron`.** The small library model is **not** asked to reason from parametric weights; it acts strictly as a **codec/translator** that (a) maps incoming user text, code, and tool observations into latent-compliant `PerceiverWorkspace` slots (`128×512`) and (b) renders `W_K^{(t)}` + `Metron`-verified plans/verdicts faithfully into natural language or typed tool/IR calls.

---

## 2. Phase 0 (`0.00 CU` Mandatory Local Prerequisite): Shared Stateful JEPA Brain & Brutal Baselines

Before allocating `1 CU` on Google Colab, implement and qualify four shared substrate upgrades locally on `fedora-blade` (`0.00 CU`):

1. **`P0.1` — Persistent Cross-Turn Latent Dialogue State (`W_K^{(t-1)} -> W_K^{(t)}` + Live `TitansFastMemory`):**
   - Carry recurrent workspace state `W_K^{(t-1)}` across turns inside `BarbEngine` session state and wire `TitansFastMemory::commit_experience` in `barb-infer` gated on `Metron`-verified facts and explicit user constraints/corrections (`titans.revision() > 0`, `<= 32 MiB` fast-memory cap, `0 B` KV leak across `>= 64` turns).
2. **`P0.2` — Unified `EnergyHead` + `Metron` Pre-Render Turn Loop:**
   - Route every conversational/engineering turn through `RecurrentCognitiveCell` (`k=1..32`) -> `5`-axis `EnergyHead` -> `Metron` (`Z3`/`Varisat`/`rustc`/`research-kb` tool execution) *before* invoking the outbound translator:
     - Low discrepancy/uncertainty -> `RenderDirect`
     - Formalizable policy, arithmetic, or Rust claim -> `HaltAndVerify` via `MetronSurfaceIr` / `rustc` witness check, feeding the exact `VerifiedToken` or counterexample witness back into `W_K^{(t)}`
     - Missing premise / underdetermined intent -> `AskClarification` (explicit epistemic abstention/question rather than guessing)
3. **`P0.3` — Multi-Turn Stateful & Tool/IR Training Views + Collapse/Lipschitz Guards:**
   - Upgrade `Split::Train`-only experience synthesis (`overlap_audit == 0` verified against all eval/holdout/ARC/HLE/`Custodian1024` splits) to paired multi-turn transitions `(W_K^{(t-1)}, u_t) -> (W_K^{(t)}, speech_act | MetronSurfaceIr | tool_call, verified_outcome)`.
   - Preserve `X-17` 1-bit operator near-miss contrast (`<` vs `<=`, `&&` vs `||`) alongside anisotropic / `MixSIGReg` covariance regularization (preventing isotropic `SIGReg` from smoothing discrete SAT/UNSAT boundaries) and spectral/Lipschitz norm bounds on `TRM` (`k=1..32`, `arXiv:2611.31513`).
4. **`P0.4` — Two Mandatory `0.00 CU` Controls (Including the Orthogonal "Brutal Baseline"):**
   - **`C0a` (`v5` Layer-0 `SoftPrefix` Baseline):** Frozen `kmosoti/barb:checkpoints/x47-optc-v5/final` (`1,768.0 MiB` VRAM).
   - **`C0b` (No-JEPA "Brutal Baseline" + Equal-Compute `k=1` Search):** Staged `Qwen2.5-Coder-1.5B-Instruct` `Q4_K_M` library model wired to the **exact same `Metron` (`Z3`/`Varisat`/`rustc`) tool loop with zero JEPA**, The separate stateful comparison pits equal-wall-clock `k=1` best-of-$N$ verifier-reranked search against `k=32` latent refinement. [Phase 0 controls and custody](phase0-controls.md). **Every promoted JEPA arm must beat `C0b`, not just `C0a`.**

---

## 3. Phase 1 (Staged Google Colab Bakeoff): Outbound Library-Translator Architectures

All translator candidates attach to the **identical Phase-0 Stateful JEPA Brain** so the bakeoff isolates translator fidelity, structured tool/IR emission, and multi-turn conversational grounding:

| Arm | Outbound Library Translator | Literature & Local Weight Donors | Stage-1 Gate (Colab) | Stage-2 Full (Colab) | Hard Kill Switch |
| :--- | :--- | :--- | :---: | :---: | :--- |
| **`C0a` / `C0b`** *(Controls)* | `C0a`: `v5` Layer-0 `SoftPrefix` (`1.5B`) · `C0b`: No-JEPA `<= 3B` Q4 + `Metron` + `k=1` best-of-$N$ | `X-47` `v5` (`8978b923`) + local Q4 UQFF/GGUF baselines | `0.00 CU` | `0.00 CU` | Reference bars that every paid arm must clear |
| **`Arm T1`** *(Deep Cross-Attn AR Translator)* | **Multi-Layer `Gen-3` `GatedWorkspaceCrossAttn` Q4 AR Translator** (`y = x + tanh(alpha_l) * CrossAttn(RMSNorm(x), W_K^{(t)})` at spaced blocks `4, 8, 12, 16, 20, 24` + chunked F32 host analytical CE) | `JEPA-Reasoner` (`arXiv:2512.19171`), `LLM-JEPA` (`arXiv:2509.14252`), `barb-codec::cross_attn` | **`<= 12.00 CU`** (`T1a`) | **`<= 40.00 CU`** (`T1b`) | Kill if `T1a` fails `real > shuffled > zero` and `T1a > C0b` on Stateful Multi-Turn Dev + `SansIO-Bench-48`, or exceeds `3,072 MiB` VRAM |
| **`Arm T2`** *(Bidirectional Block-Diffusion Translator)* | **Cross-Attended Semi-Autoregressive Block-Diffusion Translator (`BD3-LM` + `DLLM-JEPA`)** (`block_size = 16..32`, single-pass bidirectional JEPA + masked block denoising + `EnergyHead`/`Metron`-clamped parallel unmasking) | Staged local `open-dcoder-0.5B` (`/data/violet/public-models/baselines/opendcoder/d0d86d5b99960c05258bb1f8265dd91564dbac67`, `1,649 MiB` in `X-46b` `B6`), `DLLM-JEPA` (`arXiv:2606.00091`), `BD3-LM` (`arXiv:2503.09573`) | **`<= 15.00 CU`** (`T2a`) | **`<= 50.00 CU`** (`T2b`) | Kill if `T2a` fails coherent multi-turn English/Rust rendering, trails `shuffled`/`C0b`, or exceeds `3,072 MiB` VRAM / `2,500 ms` p95 |
| **`Probe T3`** *(Scoped Chunk-AE Feasibility Gate)* | **`CALM K=4` Continuous Chunk Autoencoder (`30–80M`)** (`[B, T] <-> [B, T/4, d]`, likelihood-free energy/SIGReg latent rollout scoped strictly to `research-kb` + `Metron` specialist planning — **never** standalone ungrounded chat) | `CALM` (`arXiv:2510.27688`), `VL-JEPA` (`arXiv:2512.10942`); **`LCM`/`SONAR` (`arXiv:2412.08821`) permanently excluded** | **`<= 6.00 CU`** (`T3a` round-trip gate only) | *Deferred* (`<= 30.00 CU` only if `T1` & `T2` both miss) | **Immediate kill after `T3a`** if exact `K=4` Rust/IR token reconstruction `< 99.5%` |

### Why `T1` vs `T2` Is the Decisive Translator Comparison
- **`Arm T1` (`Gen-3` Deep Cross-Attention AR)** tests whether keeping pretrained autoregressive fluency while forcing middle/upper decoder layers (`4..24`) to attend directly to `W_K^{(t)}` + `Metron` verified plans completely cures `v5`'s Layer-0 prefix washout.
- **`Arm T2` (`BD3-LM` + `DLLM-JEPA` Bidirectional Block Diffusion)** tests whether replacing causal left-to-right token generation with parallel block denoising aligned with `ModernBERT`+`TRM` bidirectional geometry (`-33%` JEPA training FLOPs vs causal `LLM-JEPA`, global constraint satisfaction across `16..32`-token spans, and native compatibility with `X-49` MPS distributions) yields cleaner typed IR/code and lower hallucination per watt — starting from `0 CU` already-staged `open-dcoder-0.5B` weights.

---

## 4. Colab Execution Discipline (`colab-operator` Skill)

1. **Zero-CU Local Cross-Build & Blade Pre-Flight:** Build generic Ubuntu 24.04 x86-64 binaries via rootless `youki` (`GLIBC <= 2.39`, zero host `RPATH`), run `fedora-blade` RTX 3060 2-step CUDA parity/VRAM smoke (`CUDA_PATH=/home/kmosoti/.cache/violet/fedora-44-r620-cu135/native/usr/local/cuda-13.5`) before every Colab run.
2. **Execution Order:** Run `Phase 0` (`0.00 CU`, including `C0b` brutal baseline) -> `Stage T1a` (`<= 12.00 CU`) & `Stage T2a` (`<= 15.00 CU`) -> optional `Probe T3a` (`<= 6.00 CU`) -> fund **Stage-2 (`T1b` or `T2b`) strictly for the Stage-1 winner(s)** that clear both `C0a` and `C0b`.
3. **Custody & Zero-Leak Teardown:** Stream `HF_TOKEN` via GNOME Keyring (`colab-hf-token`) into `0600` per-run `HF_TOKEN_PATH`, upload strictly `Split::Train` shards to private HF repos (`private == true`), cascade `a100 --high-mem -> h100 -> g4 -> l4`, bound `--max-minutes` / `--max-ccu` with staged `--resume-hf-subpath`, and verify `Active assignments: 0` and `Usage rate: 0.00/hr` after every run.

---

## 5. Local `fedora-blade` / `g15-01` Evaluation & Promotion Gates (`0.00 CU`)

Every arm is scored offline under identical prompt/tool envelopes (`<= 3,072 MiB` app VRAM, `<= 3,584 MiB` `dmem`/RSS, `0 B` swap, `0 B` retained VRAM, `0 B` recurrent KV growth):

1. **Gate `G1` — Stateful Multi-Turn Conversation, Contradiction & Tool Suite:**
   - Evaluates `real_conversations_v1.json` (`22` turns) plus a new disjoint **Stateful Multi-Turn Dev/Confirm Suite** (`>= 32` dev / `>= 64` confirm episodes covering cross-turn constraint updates, English-prose contradiction refusal, `Titans` recall after distractor turns, calibrated clarification on missing premises, and `Metron` tool calls).
   - Phase 0 reports paired Dev and task-level SansIO pass rates, effects, and confidence intervals. Promotion and non-inferiority require a separately preregistered comparison family and margin before confirmatory scoring.
2. **Gate `G2` — Sealed Formal & Executable Rust Suites (`Custodian1024` + `SansIO-Bench-48` + `X-17`):**
   - Unlocks the preserved `N = 1,024` `Custodian1024` holdout (seven McNemar comparisons against `B0` through `B6`, with one Holm family at adjusted `p < 0.05`), `X-17` (`192 + 384` 1-bit operator near-miss > Jaccard/Dice), and `SansIO-Bench-48` (`48` offline `rustc`-verified pure-Rust tasks).
3. **Promotion to Stage 2 (`X-49`):** The winning Stateful JEPA + Translator (`T1` or `T2`) becomes the locked deterministic backbone (`Arm C`) for **Study `X-49`** (`Q-B.A.R.B.` Real-Valued MPS Multi-Hypothesis Belief Tracking).
