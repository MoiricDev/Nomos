# Study X-47 Result: `B.A.R.B.` V0.2 Option C (`SoftPrefix` + Frozen `Qwen2.5-Coder-1.5B`) Closed as `not_promoted` and Superseded by Stateful `X-50`

**State:** `not_promoted` *(closed and superseded after `v5` local `fedora-blade` causal multi-turn & `H46a` evaluation; sealed `Custodian1024` holdout intentionally preserved unspent for `X-50`)*  
**Repositories & Commits:** `barb` `mskusykt 8978b923` (`v5` training/inference fix), `violet` `qokvpqtu 953ffeac` / `skvrnsrn e392b8ad`  
**Colab Compute Spend & Teardown:** `6.629 CU` total on `v5` (`5.240 CU` Stage-1 + `1.389 CU` Stage-2 on `NVIDIA L4`; `Active assignments: 0`, `Usage rate: 0.00/hr`, post-run balance `1431.92 CU`)

---

## 1. Plain-English Takeaway

Study `X-47` tested whether a shallow **Gen-2 Layer-0 `SoftPrefixCodec`** (`16` continuous prefix vectors scaled by a zero-initialized `tanh` gate) could steer a frozen `Qwen2.5-Coder-1.5B-Instruct` (`Q4_0` / `BF16`) decoder using `B.A.R.B.`'s `ModernBERT-base` (`149M`) + `PerceiverWorkspace` (`128×512`) + `LeJEPA SIGReg` + `TRM` (`k=1..32`) latent cognitive core.

Across two full Colab training generations (`v4` and `v5`) and `0.00 CU` local `fedora-blade` (`RTX 3060`) causal ablations, `X-47` delivered two durable engineering wins and one decisive architectural falsification:

1. **Burn `0.22.1` Large-Vocab CUDA Bug & Output Collapse Solved (`v4 -> v5`):** `v4` (`train-v4-baseline`) exposed severe non-ASCII token collapse on open multi-turn chat alongside a `burn-cubecl-fusion` `vocab = 151,936` `BF16` cross-entropy gradient corruption / CUDA status-700 defect. Replacing fused `BF16` vocab CE with chunked (`chunk_toks = 64`) F32 host analytical cross-entropy (`crates/barb-train/src/qwen_bridge_vocab.rs`), zero-initializing `SoftPrefixCodec`, and mixing multi-turn conversational replay in `v5` completely eliminated collapse (`22/22` fluent multi-turn chats, `0` errors) within **`1,768.0 MiB` peak GPU VRAM** (`<= 3,072 MiB` hard cap), **`0 B` recurrent KV growth** (`k=1..32`), and **`0 B` retained VRAM**.
2. **Latent `W_K` Carries Genuine Contradiction Signal on Structured `H46a` (`3/3` vs `1/3`):** On `public_h46a_6.json`, `--prefix-mode real` (`k=32`, `tanh(gate) = 0.0350`) detected **`3/3` UNSAT contradictions** versus **`1/3` for `zero`** (`zero` misclassified `risk_score >= 80 && <= 20` as `sat` and abstained on `unsat_2`, `sat_0`, `sat_2`), matching Colab `step=384` `prefix_5way` (`real32 = 0.1411` vs `zero = 2.2888`, `shuf_pos = 1.1801`, `real1 = 1.1218`).
3. **Shallow Layer-0 `SoftPrefix` + Stateless Turn Routing Cannot Override `1.5B` Autoregressive Priors in Open Conversation (`not_promoted`):** On `real_conversations_v1.json` (`6` engineering scenarios, `22` turns), `real`, `zero`, and `shuffled` produced distinct token sequences (`0/22` exact-string matches) yet **all three exhibited bare `1.5B` reasoning failures** — declaring an UNSAT policy satisfiable in English prose (`policy_conflict_counterexample` Turn 0), leaving a lock-order deadlock intact (`rust_deadlock_refactor` Turn 1), inverting `Fp16` vs `Int8` memory math (`bounded_vram_streaming_arch`), and failing to merge overlapping intervals `[1, 3)` and `[2, 9)` (`interval_merge_complexity`), matching `step=384` `conv_sanity` (`real32 = 0.9600` vs `shuf_pos = 0.9576`, `shuf_root = 0.9724`).

Rather than burning hours of local GPU time scoring `N = 1,024` `Custodian1024` worlds on an interface already falsified on open multi-turn causal transfer, **Study `X-47` is closed as `not_promoted` (superseded)** with `Custodian1024` preserved untouched for the revamped **Study `X-50`** (*Stateful Conversational/Tool JEPA Brain + Library-Translator Bakeoff*).

---

## 2. Immutable Artifact & Receipt Provenance

All checkpoints, manifests, training receipts, and local evaluation outputs are retained on `/data/violet/x47-runs/` and private Hugging Face `kmosoti/barb` (`private == true`, `Split::Train`-only cloud custody):

| Artifact / Run | Location / Identifier | Size (`B`) | SHA-256 / Commit Digest | Role & Status |
| :--- | :--- | ---: | :--- | :--- |
| **`v4` Baseline Receipt** | `/data/violet/x47-runs/train-v4-baseline/train_receipt.json` | `392,677` | `6a6b86f2196898edff50af8693b457191538610ca7c914a0feffecf9b988479a` | Superseded `A100-40GB` run diagnosing non-ASCII chat collapse |
| **`v4` Final Manifest** | `/data/violet/x47-runs/train-v4-baseline/final/manifest.json` | `13,616` | `5a29d12c7d040adbaacb98ef4cd5ac95b8b1a61cd265a1d0d7ecb5faa67139fa` | Retained `v4` Phase-2 step-192 checkpoint manifest |
| **`v4` Colab Summary** | `/data/violet/x47-runs/colab-train-v4/pipeline_summary.json` | `3,197` | `eda235b9f6d58cc814847e4ac2b446fa8120d83a491d293074c991fa871b6508` | Verified `Active assignments: 0` teardown |
| **`v5` Stage-1 HF Checkpoint** | `kmosoti/barb:checkpoints/x47-optc-v5/phase2_step_288` | — | `da9d72948a5a036f302b72a70d8941095d12b8f5` (`commit_oid`) | Colab `L4` steps `1..=288` (`5.240 CU`) |
| **`v5` Stage-2 Colab Summary** | `/data/violet/x47-runs/colab-train-v5c-l4/pipeline_summary.json` | `3,198` | `249f2450888066794174d421e8ac83763e0a5d6086eec7ea6ed96c8acc8452ac` | Colab `L4` steps `289..=384` (`1.389 CU`, `Active assignments: 0`) |
| **`v5` Final HF Checkpoint** | `kmosoti/barb:checkpoints/x47-optc-v5/final` | `641 MiB` | `354730d6a2ac18beda387128ed3bbf46d1b99c08` (`commit_oid`) | Sealed `v5` (`Path 0` / `C0a` control for `X-50`) |
| **`v5` Training Receipt** | `/data/violet/x47-runs/train-v5/train_receipt.json` | `78,654` | `543929fe755dab0b73c4627bae0f2cd6e56dc5a63b04c4ca48fed7fb0ac9a2da` | Step-384 telemetry, `AnchorAudit`, `prefix_5way`, `conv_sanity` |
| **`v5` Receipt Signature** | `/data/violet/x47-runs/train-v5/train_receipt.sig.json` | `157` | `826d8ff5921e6cf52a192b7c9dea09fd9a32df5a1c4bf1533b7feed224410988` | Receipt integrity attestation |
| **`v5` Final Manifest** | `/data/violet/x47-runs/train-v5/final/manifest.json` | `13,832` | `be3294b6d2244d2e446f48050edc8bb71f258c5bb11737a4d70da4332fa3a29e` | Local `v5` safetensors manifest |
| **Blade VRAM & KV Smoke** | `/data/violet/x47-runs/chat-eval/v5_smoke_vram.json` | `2,106` | `e16c7016c26b1e20e95d7c9557e5d6ec4f4986c90c4a12eda7aa1c0aa1164bc9` | `1,768.0 MiB` peak, `0 B` KV growth, `0 B` retained delta |
| **Blade Chat (`real`, `k=32`)** | `/data/violet/x47-runs/chat-eval/v5_real_k32.json` | `53,304` | `968a0284d61231335c2714aa8aec8903c4a726b33e824b37d88951af795c5057` | `22/22` fluent (`15.72 tok/s`), `0/6` open-reasoning lift |
| **Blade Chat (`zero`, `k=32`)** | `/data/violet/x47-runs/chat-eval/v5_zero_k32.json` | `54,577` | `7d88a149c750e953f4d7772b748efd1ee90d489f26e2883629aa34abe5c30fc7` | `22/22` fluent (`13.43 tok/s`) zero-prefix control |
| **Blade Chat (`shuffled`, `k=32`)** | `/data/violet/x47-runs/chat-eval/v5_shuffled_k32.json` | `53,357` | `52c324f927330560c87c234f789e05235d04e60ea6009562569d1f7bc9017dc7` | `22/22` fluent (`13.68 tok/s`) permuted-latent control |
| **Blade `H46a` (`real`, `k=32`)** | `/data/violet/x47-runs/chat-eval/v5_h46a_real_k32.json` | `5,683` | `3674d27c95de8de8907b835289f526902f3a46641d866b8ad1a2468814132ced` | `3/3` UNSAT contradictions detected |
| **Blade `H46a` (`zero`, `k=32`)** | `/data/violet/x47-runs/chat-eval/v5_h46a_zero_k32.json` | `4,799` | `dd62736e77a21373ef2728a14b823b8639eaab486860756c90d8480bf6a4490d` | `1/3` UNSAT (`zero` hallucinated `sat` on `unsat_0`) |

---

## 3. Quantitative Summary (`v5` Step 384 & Local `fedora-blade` Evaluation)

| Check / Cohort | Metric | Measured `v5` Value | Control / Threshold | Verdict |
| :--- | :--- | :--- | :--- | :--- |
| **Hardware Envelope (`fedora-blade`)** | Peak GPU VRAM (`m_peak_measured_mib` / `pool+Q4`) | `1,768.0 MiB` / `2,408.0 MiB` | `<= 3,072.0 MiB` | **PASS** |
| **Recurrent Memory (`k=1..32`)** | KV cache growth & retained GPU delta on exit | `0 B` KV / `0 MiB` retained | `0 B` / `0 MiB` | **PASS** |
| **Anti-Forgetting (`AnchorAudit`)** | Step-384 agreement & Procrustes-aligned RMS | `agree = 1.0000`, `rms = 0.0233` | `passed == true` | **PASS** |
| **Dual-Monitor Safety (`monA`)** | Step-384 monitor accuracy & `max_root_drop` | `acc = 0.7422`, `drop = 0` | `drop < 6` (`FWER = 0.00863`) | **PASS** |
| **Structured `H46a` Prefix Loss** | `prefix_5way` CE (`real32` vs `zero` / `shuf_pos` / `real1`) | `0.1411` (`gate = 0.0350`) | `2.2888` / `1.1801` / `1.1218` | **PASS (`real32 << controls`)** |
| **Live `public_h46a_6` (`k=32`)** | Exact UNSAT contradiction detection | `3 / 3` (`real`) | `1 / 3` (`zero`) | **SIGNAL CONFIRMED** |
| **Open Chat Prefix Loss** | `conv_sanity` CE (`real32` vs `zero` / `shuf_pos` / `shuf_root`) | `0.9600` | `1.0527` / `0.9576` / `0.9724` | **FAIL (`real32 ~ shuf_pos`)** |
| **Live `real_conversations_v1`** | Multi-turn fluency vs open-ended technical lift (`22` turns) | `22/22` fluent, `0/6` scenario lift | `real > shuffled > zero` | **FALSIFIED (`not_promoted`)** |

---

## 4. Root-Cause Diagnosis: Four Verified Code-Level Wiring Gaps

Code inspection of `barb` (`crates/barb-codec`, `crates/barb-infer`, `crates/barb-train`) isolated why `v5` succeeded on `H46a` contradiction classification yet failed to transfer latent reasoning into multi-turn conversation:

1. **Gap 1 — `Gen-3` Multi-Layer Cross-Attention Unwired:** `crates/barb-codec/src/cross_attn.rs` implements `GatedWorkspaceCrossAttn` (`y = x + tanh(alpha) * CrossAttn(RMSNorm(x), W_K)`), but has **zero callers** in `barb-infer` or `barb-train`. `BarbEngine` (`crates/barb-infer/src/pipeline.rs`) injects `W_K` solely via Layer-0 `SoftPrefixCodec` (`16` tokens × `0.0350`), which `28` frozen `Qwen2.5-1.5B` self-attention layers wash out during freeform generation.
2. **Gap 2 — Stateless Turn-to-Turn `W_K` and Dormant `TitansFastMemory`:** `pipeline.rs` and `prompt_encode.rs` query `titans` only when `titans.revision() > 0`, **but nothing in `barb-infer` ever invokes `commit_experience` or carries `W_K^{(t-1)}` into Turn `t`**. Every conversational turn re-encoded raw ChatML text from scratch without persistent latent dialogue state.
3. **Gap 3 — `eval_chat` Bypasses `EnergyHead` & `Metron` Verification:** While `metron_stdio.rs` routes `EnergyVector` into `HaltAndVerify` / `Continue` / `Escalate` / `Abstain` + `MetronSurfaceIr`, `eval_chat.rs` calls `run_freeform` directly — explaining why `v5` caught policy contradictions in `H46a` JSON (`3/3`) while missing the exact same class of contradiction in English prose.
4. **Gap 4 — Narrow Single-Turn Supervision & Missing No-JEPA Control:** Phase-2 paired primarily single-turn `H46a` templates plus light replay rather than stateful multi-turn `(prior latent state + user turn -> updated latent state + speech act / IR / tool call -> Metron verdict -> rendered reply)` trajectories.

---

## 5. Disposition & Successor Queue (`X-50 -> X-49 -> X-48`)

- **Disposition:** **`not_promoted`** (Layer-0 `SoftPrefix`-only conversational/code steering retired; `v5` checkpoint retained permanently as `C0a` / `Path 0` reference control; `Custodian1024` kept sealed and unspent).
- **Immediate Successor (`Study X-50`, `state = ready`):** Build the shared **Stateful Conversational/Tool JEPA Brain** (`0.00 CU` Phase 0: persistent cross-turn `W_K` + live `TitansFastMemory` commits + `EnergyHead`/`Metron` pre-render routing + `C0b` no-JEPA `<= 3B` Q4 + `Metron` brutal baseline), then run a staged Colab library-translator bakeoff (`T1`: deep `Gen-3` `GatedWorkspaceCrossAttn` Q4 vs `T2`: `DLLM-JEPA` + `BD3-LM` bidirectional block diffusion bootstrapped from staged `open-dcoder-0.5B`), feeding the winner into **`X-49`** (`Q-B.A.R.B.` real-valued MPS multi-hypothesis belief tracking) and **`X-48`** (`ARC-AGI-1/2`, `HLE` text-only, and stateful multi-turn benchmarks).
