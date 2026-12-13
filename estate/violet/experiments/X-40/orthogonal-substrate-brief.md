# Study X-40 Orthogonal Research Proposal Brief & External Bibliography Archive

- **Captured Date:** `2026-11-25`
- **Scope:** Preserves verbatim the operator-supplied orthogonal research proposal on multi-timescale cognitive substrates (`Titans`, `Nested Learning / HOPE`, `LeJEPA / SIGReg`, `LeWorldModel`, `Adaptive LeWorldModel`, `Inkling`, `TTT-Linear / TTT-MLP`, `CLS`, `Neuro-Symbolic Continual Learning`, `Continual Knowledge Graph Embedding`), heterogeneous memory layout, `U(e)` surprise-utility gating, G15 storage arithmetic, and proposed Variant A–G continual-world evaluation, together with the verified external primary bibliography sheet audited in [`orthogonal-substrate-pi.md`](orthogonal-substrate-pi.md).
- **Caveat:** Design proposal and external literature summary only. Contains **zero** Violet candidate runs, receipts, or measured Blade/Colab endpoints. Unmeasured mechanisms remain prospective hypotheses (`open hypothesis` / `design vocabulary` / `risk`) subject to X-40's binding gate queue (`X-41 -> X-42 -> conditional X-43`) and [`orthogonal-substrate-pi.md`](orthogonal-substrate-pi.md).

---

## 1. Verified External Bibliography Sheet (2026-11-25 Grounding)

1. **Titans:** Ali Behrouz, Peilin Zhong, Vahab Mirrokni (Google Research, NeurIPS 2025). *"Titans: Learning to Memorize at Test Time."* Attention (short-term), test-time surprise-gradient updated neural long-term memory (`-\nabla_M \ell_t` with momentum `S_t` and forgetting `(1-\alpha_t)`), and fixed persistent task tokens.
2. **Nested Learning & HOPE:** Ali Behrouz et al. (Google Research, `arXiv:2512.24695`, *"Nested Learning: The Illusion of Deep Learning Architectures"*). Coupled multi-frequency optimization problems, Continuum Memory System (CMS), and **HOPE** self-modifying sequence architecture.
3. **LeJEPA / SIGReg / LeWorldModel / Adaptive LeWorldModel:**
   - **LeJEPA:** Self-supervised JEPA using **SIGReg** (Sketched Isotropic Gaussian Regularization) to prevent representation collapse without EMA/stop-gradients.
   - **LeWorldModel (LeWM, March 2026):** ~15M parameter end-to-end JEPA world model from pixels using next-embedding prediction + SIGReg.
   - **Adaptive LeWorldModel (ALeWM, Sept 2026):** Introduces **MixSIGReg** and prefix-concentrated adaptive latent capacity.
4. **Inkling:** Thinking Machines Lab looped/depth-recurrent transformer family (e.g., *Inkling 2 Mini*).
5. **TTT-Linear & TTT-MLP:** Yu Sun et al. (ICML / PMLR, *"Learning to (Learn at Test Time): RNNs with Expressive Hidden States"*). Hidden state as an inner learnable linear/MLP model updated at test time.
6. **Complementary Learning Systems (CLS):** McClelland, McNaughton, & O'Reilly (1995), fast hippocampal acquisition + slow neocortical consolidation.
7. **Neuro-Symbolic Continual Learning & Reasoning Shortcuts:** Emanuele Marconato et al. (ICML 2023 PMLR, *"Neuro-Symbolic Continual Learning: Knowledge, Reasoning Shortcuts and Concept Rehearsal"*; *BEARS*).
8. **Continual Knowledge Graph Embedding (CKGE):** Incremental entity/relation adaptation methods (e.g., *IncDE*, *FastKGE* / *IncLoRA*).

---

## 2. Verbatim Operator-Supplied Orthogonal Proposal

I think this exposes a deeper architectural limitation in conventional AI: we treat a model as a finished artifact rather than a continuously evolving computational system.

Your distinction between a durable representational snapshot and a living substrate is important. A checkpoint should be a recoverable state of an intelligence system, not necessarily the permanent boundary of its knowledge or capabilities.

I would, however, distinguish between two propositions:

* The intelligence system should always be capable of learning.
* Every part of the intelligence system should continually change.

The first is a compelling architectural objective. The second can undermine accumulated knowledge, reproducibility, security and reasoning consistency.

The more interesting solution is a system with multiple forms of plasticity operating at different timescales, where knowledge, representations, predictive models and even learning mechanisms can evolve without requiring the entire system to be retrained.

### 1. Expanding the research fusion

We now have a collection of complementary mechanisms rather than a single neural architecture.

| Research family | Computational responsibility |
| --- | --- |
| Inkling | Recurrent computation and cross-pass communication |
| Diffusion | Construct and revise possible solutions |
| JEPA | Learn predictive representations |
| LeJEPA | Regularize latent geometry |
| Titans | Learn and memorize during inference |
| Nested Learning / HOPE | Multiple learning rates and self-modifying memory |
| Neuro-symbolic AI | Explicit concepts, relations and logical inference |
| Knowledge graph embeddings | Continuous representations of symbolic relationships |
| Continual learning | Knowledge acquisition and retention |
| Formal methods | Verification and behavioral invariants |

Together, these suggest something closer to an adaptive cognitive substrate than a conventional language model.

The fundamental unit of intelligence would no longer be the token or even the neural network. It would be the evolving relationship between observations, representations, predictions, symbolic knowledge and verified experience.

### 2. Titans is a starting point, not the destination

Google's Titans, published at NeurIPS 2025, introduces a neural memory module whose parameters change during inference. It learns from incoming information using a gradient-based measure of surprise.

Its memory architecture distinguishes three concerns:
- **Short-term memory:** Attention · Immediate context · Rapidly changing
- **Neural long-term memory:** Learned associations · Updated during inference
- **Persistent memory:** Pretrained, task-level knowledge · Fixed during ordinary inference

A simplified Titans-style memory update is:
`S_t = \eta_t S_{t-1} - \gamma_t \nabla_M \ell_t`, `M_t = (1 - \alpha_t) M_{t-1} + S_t`
where `M` is the neural memory, `S` accumulates surprise-related updates, `\gamma_t` controls learning, `\eta_t` controls momentum and `\alpha_t` controls forgetting.

#### Nested Learning and HOPE go further

Google's subsequent Nested Learning (`arXiv:2512.24695`) research proposes viewing neural networks as interconnected optimization systems, each with its own information flow and update frequency. Its HOPE architecture explores self-modifying learning modules and a continuum of memory timescales. Complementary Learning Systems (1995) provides an older scientific precedent for fast episodic acquisition coexisting with slower generalized integration.

### 3. The substrate should be heterogeneous

Proposed five cognitive substrates:
- **Latent substrate:** Continuous representations, similarity, abstractions and prediction (Embeddings: semantic association; similarity does not imply truth)
- **Symbolic substrate:** Concepts, identities, rules, relationships and constraints (Symbolic graphs: explicit knowledge; brittle without grounding)
- **Plastic neural substrate:** Adaptive associations, learned dynamics and procedural capabilities (Neural weights: generalization; difficult to inspect/correct)
- **Episodic substrate:** Observations, experiences, evidence and historical changes (Episodic records: historical fidelity; storage/retrieval costs)
- **Executable substrate:** Algorithms, formal inference, tools, simulators and verifiers (Executable functions: precise behavior; limited to implemented semantics)

### 4. Embeddings as living semantic representations

```rust
struct Concept {
    id: ConceptId,
    relations: RelationSet,
    evidence: EvidenceRefs,
    constraints: ConstraintSet,
    representations: Vec<EmbeddingRef>,
    procedures: Vec<ProcedureRef>,
    revision: Revision,
}
```

Hidden mathematical problem — **representation drift**: `E_{\theta_t}(x) != E_{\theta_{t+1}}(x)` including arbitrary rotations with identical marginal statistics (not solved by `SIGReg`). Embeddings must be versioned derived state, never permanent concept identifiers.

### 5. Neuro-symbolic intelligence as bidirectional computation

Closed learning loop: `Perception -> Abstraction -> Prediction -> Verification -> Adaptation`. Must guard against **reasoning shortcuts** (`Neuro-Symbolic Continual Learning`, PMLR) by grounding symbols in executable behavior.

### 6. The continuum of plasticity

Faster -> Slower conceptual timescales: Recurrent state -> Diffusion state -> Working memory -> Fast neural memory -> Symbolic knowledge -> Concept embeddings -> Predictive dynamics -> Core neural weights -> Learning mechanisms. Slower mutations require stronger evidence and verification gates.

### 7. JEPA surprise as the driver of continual learning

`\hat z_{t+1} = P_\theta(z_t, a_t)`, `z_{t+1} = E_\phi(x_{t+1})`, `\delta_t = \|z_{t+1} - \hat z_{t+1}\|^2`. Because surprising != true/safe, introduces proposed utility `U(e) = w_s S(e) + w_r R(e) + w_i I(e) - w_c C(e) - w_h H(e)` with separate hard evidence-quality and permission gates.

### 8. Diffusion as imagination, not experience

Imagined trajectories must never silently become observed facts (`self-reinforcing epistemic feedback loop`).

### 9. An evolving computational graph

Bounded module composition first (learn when to invoke before restructuring); connects to Tesseract executable-function graph without automatic project merge.

### 10. The unified architecture

Stateful transition `(y_t, S_{t+1}) = F(S_t, x_t, b_t)` over `S_t = (\Theta_t, M_t, G_t, E_t, H_t, C_t)` with **snapshot isolation** during candidate reasoning.

### 11. Could this actually run on your G15?

4 GB RTX 3050 Ti GPU + 8 GB RAM (Rust-native Burn/CubeCL/Candle, starting with `TTT-Linear` / `TTT-MLP`):
- `240M` params FP16 = `480 MB`
- `940,000` stored concepts × `512` dim × FP16 = `962.6 MB`
- Combined raw payload = `33.6%` of `4 GiB` VRAM (excludes activations, gradients, optimizer state, graph indexes, neural memory, runtime buffers, and metadata; embeddings need not reside on GPU).

### 12. Prioritized donors & 13. Variant A–G falsification plan & 14. Ultimate research question

Compare Variants **A** (Frozen) through **G** (Complete continual-learning fusion) in a continually changing executable world under prequential predict-before-reveal metrics (`Plasticity`, `Stability`, `Transfer`, `Correction`, `Efficiency`, `Compositionality`, `Integrity`). Research question: *"Can a bounded, heterogeneous, continually adapting computational substrate acquire, retain, compose and revise capabilities more efficiently than a conventional pretrained neural network under equivalent resource constraints?"*
