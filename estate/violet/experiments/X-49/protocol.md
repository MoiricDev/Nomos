# Study X-49 Protocol (`Q-B.A.R.B.` / `UWM-JEPA`): Real-Valued Tensor-Network MPS Multi-Hypothesis Belief State on the Stateful JEPA Brain

**State:** `waiting` (prerequisites: `["X-50"]`; Stage 2 of the revamped 3-stage `X-50 -> X-49 -> X-48` program, preregistered at `0.00 CU`)  
**Scope & Non-Goals:** Layer a factorized **Matrix Product State (`MPS`, $O(n d \chi^2)$)** multi-hypothesis latent belief representation (Priority #1: real-valued pure-Rust `Burn` + `CubeCL` contractions; Priority #2: conditional complex phase interference $\psi_i = r_i e^{i\phi_i}$ ablation) onto the **Stage-1 (`X-50`) winning Stateful JEPA Brain + Library Translator**. Tests whether maintaining correlated distributions over partially observed user intents, hidden system states, and competing engineering hypotheses in latent space outperforms both deterministic stateful JEPA (`Arm C`, `X-50` winner) and a matched-budget classical probabilistic mixture JEPA (`Arm B` kill-switch) within `<= 3,072 MiB` peak local app VRAM (`0 B` retained). Explicitly **excludes** quantum circuit simulation and makes **zero** quantum hardware or exponential speedup claims.

---

## 1. Central Research Question (Post-`X-50` Partial Observability & Belief Tracking)

> *Once `Study X-50` establishes a working Stateful JEPA Brain + `Metron` + Library Translator (`Gen-3` Cross-Attention or `BD3-LM` Block Diffusion), deterministic workspace state $W_K^{(t)}$ still commits to a **single point estimate** per turn. Under partial observability (`UWM-JEPA`, `arXiv:2605.25313`) — ambiguous user requirements, unobserved root causes in debugging, or coupled `Nomos`/`FabricO11y` infrastructure knobs — can a real-valued $O(n d \chi^2)$ MPS belief state track correlated competing hypotheses across turns, ask higher-information-gain clarifying questions, and collapse cleanly via `Metron` verification while beating a matched-parameter classical mixture JEPA (`Arm B`) inside `<= 3,072 MiB` VRAM?*

---

## 2. Six Computational Principles & Post-`X-50` Architecture Mapping

Priority order: **Real-valued Tensor-Network MPS (#1)** -> **Complex-valued phase interference (#2, strictly gated on #1 beating classical controls)** -> Simulated quantum circuits (#3, out of scope).

| Principle | Research Donor | Responsibility | Post-`X-50` `B.A.R.B.` / `Metron` Mapping |
| --- | --- | --- | --- |
| **1. Stateful latent transition & memory** | `LeJEPA`, `UWM-JEPA` (`arXiv:2605.25313`), `Titans` | Encode turns/observations and propagate cross-turn dialogue & world state | `X-50` Phase-0 Stateful `PerceiverWorkspace` (`W_K^{(t)}`) + live `TitansFastMemory` + `MixSIGReg`/`X-17` |
| **2. Factorized multi-hypothesis belief (`MPS`)** | Tensor-network Born machines / MPS (`O(n d \chi^2)`) | Represent correlated joint beliefs over $n$ coupled latent intent/constraint variables without $O(d^n)$ blowup or token tree search | New `barb-core::mps` real-valued MPS belief module over `W_K^{(t)}` hypothesis factors (`Arm D` / `Arm F`) |
| **3. Conditional phase interference** | Complex-valued networks ($\psi_i = r_i e^{i\phi_i}$) | Test empirically whether relative phase $\Delta\phi$ improves incompatible-branch cancellation over real MPS | Isolated `Arm E` ablation (**unlocked only if real-valued `Arm D` beats `Arm B` & `Arm C`**; solver verification remains mandatory) |
| **4. Recursive refinement (`TRM`)** | Tiny Recursive Models + spectral bounds (`arXiv:2611.31513`) | Refine MPS marginals / latent state across `k = 1..32` at `0 B` recurrent KV growth | `barb-core::RecurrentCognitiveCell` |
| **5. Energy & epistemic entropy routing** | `EBM` + `Inside-JEPA` / `UWM-JEPA` uncertainty | Score candidate contractions across `5` energy axes + belief entropy to choose `RenderDirect`, `AskClarification`, or `HaltAndVerify` | `barb-core::EnergyHead` + MPS marginal entropy gate |
| **6. Symbolic measurement & translator** | `Metron` (`Z3`/`Varisat`/`rustc`), `Nomos`/`FabricO11y`, `X-50` Translator | Collapse incompatible hypotheses via exact solver/compiler checks or targeted user clarification; verbalize via `X-50` winning translator (`T1` or `T2`) | `../metron/agent` (`VerifiedToken`) + `X-50` promoted outbound codec |

### Tensor-Network Scaling Anchor
For $n = 30$ binary hypothesis variables ($d = 2$) and bond dimension $\chi = 54$, dense joint storage requires $2^{30}$ amplitudes (`8,192 MiB`), whereas a real-valued MPS requires `163,512` parameters (`< 0.65 MiB` in FP32 plus bounded contraction scratch), fitting effortlessly inside the `<= 200 MiB` workspace slice of `B.A.R.B.`'s `<= 3,072 MiB` local VRAM envelope (`1,768 MiB` measured base in `X-47` `v5`, `1,649 MiB` in `X-46b` `B6`).

---

## 3. Staged Six-Arm Falsification Matrix (`Arms A–F`)

Evaluated under **matched parameter count, matched Colab training CU, matched wall-clock inference budget, and identical `X-50` outbound translator + `Metron` verifier**:

| Arm | Architecture | Primary Question Isolated | Execution Gate |
| --- | --- | --- | --- |
| **`A`** | Single-step deterministic Stateful JEPA (`k = 1`, `X-50` translator) | Non-recurrent deterministic baseline | Stage 1 |
| **`B`** | Stateful JEPA + **classical $M$-component diagonal/low-rank Gaussian/categorical mixture** | **Primary non-quantum kill-switch control** for multi-hypothesis belief tracking | Stage 1 |
| **`C`** | Deterministic Stateful JEPA + `TRM` (`k = 32`, **`X-50` promoted winner**) | Incumbent deterministic recurrent stateful baseline | Stage 1 (`0 CU` reuse) |
| **`D`** | Stateful JEPA + **real-valued MPS belief state** (`k = 1`) | Pure value of $O(n d \chi^2)$ correlated factorization over `A` and `B` | Stage 1 |
| **`F`** | Stateful JEPA + **real-valued MPS + `TRM` refinement (`k = 32`, `Q-B.A.R.B.-Real`)** | Combined value of correlated multi-hypothesis belief + iterative refinement over `B` and `C` | Stage 1 |
| **`E`** | Stateful JEPA + **complex-valued MPS ($\psi_i = r_i e^{i\phi_i}$)** | Incremental value vs 2× FLOP/storage cost of complex phase interference | **Stage 2 ONLY if `D` or `F` beats `B` & `C`** |

---

## 4. Benchmark Suites & Eight Mandatory Metrics

Evaluated locally (`0.00 CU`) on `fedora-blade` (`RTX 3060`) and `g15-01` (`RTX 3050 Ti`):
1. **Partially Observable Multi-Turn Troubleshooting & Ambiguous-Intent Dialogue Suite:** Multi-turn episodes where `2–4` latent root causes or user constraints remain consistent with Turn 1–2 evidence until narrowed by diagnostic tool calls or `AskClarification` turns.
2. **Coupled Engineering & Infrastructure State Worlds:** Dependency DAG repair, `SansIO-Bench-48`, `Custodian1024` ambiguous/multi-frame slices, and offline `Nomos`/`FabricO11y` node-configuration optimization (`g15-01` / `fedora-blade` VRAM/thermal/latency constraint satisfaction).

### Eight Required Measurements & Explicit Kill Switch
1. Paired accuracy on unseen partially observable multi-turn & dependency worlds (exact McNemar `p < 0.05` vs `Arm B` and `Arm C`)
2. Verified valid solutions per second (end-to-end wall clock including `Metron` / `rustc` checks)
3. Reasoning accuracy per watt (`FabricO11y` / GPU power telemetry)
4. Peak VRAM (`M_peak <= 3,072 MiB`, `<= 3,584 MiB` `dmem`/RSS, `0 B` swap, `0 B` retained VRAM)
5. Uncertainty calibration (`ECE` / `RMS-ECE`) and clarification efficiency (turns to resolve latent ambiguity without false commitment)
6. Pre- vs post-`Metron` constraint violation rate
7. Horizon generalization ($n$ coupled variables and turn depth)
8. Continual adaptation without forgetting (`AnchorAudit` invariance)

**Kill Switch:** If classical mixture JEPA (`Arm B`) or deterministic `X-50` winner (`Arm C`) matches or beats real-valued MPS (`Arms D/F`), close `X-49` as `not_promoted` (skipping `Arm E`) and advance the `X-50` deterministic winner directly into **Study `X-48`**. If `Arm F` (`Q-B.A.R.B.-Real`) clears `B` and `C` within `<= 3,072 MiB` VRAM, promote it as `Arm A6` alongside the `X-50` winner in **Study `X-48`**.
