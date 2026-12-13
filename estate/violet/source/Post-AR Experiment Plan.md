# Post-AR GPU Research: Knowledge Graph and Experimental Plan

**Version:** `0.1.0-research`  |  **Date:** 2026-11-17  |  **Status:** Design and preregistration only

> This is a research program, not a model or software implementation. No new GitHub repository, training run, GPU configuration, or modification to any of the five production repositories has been performed.

## 1. Objective, scope, and corrected model ownership

A **single proposed experimental Rust monorepo** will test alternative post-autoregressive model families and the narrow, versioned interfaces that might later connect five existing projects. It is not a plan to merge those projects. The key user correction is binding: **Tesseract is intended to be a trainable post-AR model architecture and the systems around it**: training, inference, persistent developmental memory, action-conditioned reasoning, representation revision, and evaluation. Coding is an exactness-rich experimental domain, not an exclusive identity for Tesseract.

Metron is the **bounded agent and execution harness**, CEGAR provides **property-scoped verification and counterexamples**, FabricO11y provides **causal and completeness-aware operational evidence**, and Nomos retains **declarative infrastructure convergence** with independent host-action authority.

The immediate deliverables are a typed property graph, a source and claim registry, falsifiable experiments, hardware gates, and a staged future monorepo design. Implementing models or scaffolding repositories is a separate decision.

## 2. Epistemic audit of the Gemini Carbon synthesis

The supplied synthesis connects valuable bodies of work but over-couples them into one pipeline. Specific corrections:

1. **Execution-supervised does not mean non-autoregressive.** Meta's Code World Model is a decoder-only AR model trained with code execution traces. It is a valuable supervision reference, not an architecture satisfying the post-AR research goal.
2. **One-step prediction quality is not planning quality.** A low JEPA loss does not prove controllable latent states or useful rollouts. Evaluate goal success, counterexample sensitivity and long-horizon transfer directly.
3. **Symbolic checks are scoped.** Kani, Verus, SMT, compiler checks and tests prove or inspect different properties under different assumptions. Record `Proved`, `Refuted`, `Tested` and `Unknown` rather than a universal `VerifiedSafe` bit.
4. **Discrete generation is not the same as semantic correctness.** Masked, diffusion and flow-based models can refine many positions, but repeated denoising may erase throughput benefits on a small GPU; lexical/AST well-formedness is not behavioral equivalence.
5. **Published tok/s is not transferable.** H100/H20 diffusion coding results cannot establish speed, power or feasibility on a 4 GiB-limited RTX 3060 laptop.
6. **Stream completeness is scoped.** A closed watermark over known sources cannot guarantee that real-world evidence is complete. Allow an explicit unknown state.
7. **No automatic weight change from operational anomaly.** Incomplete or adversarial evidence can contaminate model revisions; updates must be isolated, validated and reversible.
8. **Nomos is a fifth first-class project, not an auxiliary policy layer.** Its Canon/Cell/Loom/Warp/Substrate architecture already owns infrastructure reconciliation.

Every claim above is linked to paper or repository sources in `CLAIMS` and `SOURCES`. A paper's reported numbers are `source-reported`, not locally reproduced.

## 3. Hardware and scientific acceptance envelope

**Target assumption to validate locally:** Fedora Blade, Intel i7-10750H, 32 GiB system RAM, mobile RTX 3060 GPU with 6 GiB physical VRAM. **GPU is mandatory** for learning-model experiments, not deferred. CPU is retained as an exact transition oracle, a low-level numerical reference, and a differential-test backend.

**Requested GPU allocation budget:** at most **4,096 MiB = 4,294,967,296 bytes**. Count CUDA context, weights, activations, gradients, optimizer state, temporary kernels, allocator overhead and fragmentation. GPU model-file size is not peak memory, and available-memory polling is not a hard quota. Concurrent desktop workloads consume additional physical VRAM.

A hard memory limit may be obtainable with NVIDIA MPS controls or newer MPS v3 cgroup memory limits, but prerequisites and driver/kernel support **have not been tested on the actual laptop**. NVIDIA documents the hard limit as allocation-time OOM on supported configurations. X-00 requires device/driver/CUDA/cgroup enumeration, isolation, reading back the configured quota and a deliberately over-limit allocation that fails. If this cannot be demonstrated, the strict-budget GPU trials must be marked **blocked** rather than silently relaxed or described as compliant. Sources: https://docs.nvidia.com/deploy/mps/620/mpsv3-memory-partitioning.html and https://docs.nvidia.com/deploy/mps/latest/when-to-use-mps.html

The training backend is an experimental choice, not a decree. Compare Rust-native **Burn/CubeCL CUDA** and **Candle CUDA** for kernel availability, compile-time host-memory footprint, forward/backward parity against CPU, training step time, runtime GPU peak and failure handling. Lock Rust 1.100.x and Edition 2024 in future implementation metadata; no Python runtime should be required. All proposed model sizes are preliminary until measured X-01 results.

## 4. Competing post-AR architecture families

| Candidate | Central mechanism | Why it might win | Strongest challenge | Decisive test |
|---|---|---|---|---|
| **Action-conditioned JEPA** | Encode `(state, action)` and predict a future latent embedding, with anti-collapse objective | Efficient dynamics/abstract composition without surface decoding | Latent aliasing hides exact state, low 1-step error yet poor planning | X-03: held-out goal success at horizons 1, 3, 5, 10 |
| **Masked discrete denoiser** | Non-causal contextual token/typed-IR reconstruction and iterative edits | Parallel local repairs and constraints | Multiple global denoise passes lose on small GPU; exact semantics still external | X-04: time-to-valid-edit + semantic pass at equal compute |
| **Discrete flow matching** | Learn discrete probability flow between noise and structured outputs | Potential fewer controlled refinement steps | Training stability and inference cost unknown at this scale | X-05: Pareto accuracy vs steps vs VRAM |
| **Global learned energy** | Score candidate transition/action compatibility for optimization | Can rank structured proposals independently of next-token decoding | Exploitable surrogate and expensive search | X-06: adversarial unrealizable-transition ranking |
| **Typed grammar/AST model** | Construct typed edits/graphs from constraints | Built-in syntactic validity, compositional structures | Grammar can hand-code the answer; syntax ≠ semantics | X-04 structure-controlled ablation |
| **Matched classical and tiny AR controls** | Tabular/FSM/recurrent and causal decoder | Cheap, difficult-to-beat baselines; scientifically necessary | Less expressive at scale, but often better at tiny scale | X-02–X-04 controls |
| **JEPA + typed masked decoder** | Latent prediction conditions structurally constrained non-causal generation | Could combine long-horizon abstraction and exact surface output | Complexity and hidden resource confounders; not independently justified | X-07 only after X-03 and X-04 survive |

The main JEPA hypothesis uses a predictor loss for future embeddings plus a separately measured anti-collapse regularizer. The denoiser uses a masked reconstruction objective over discrete/typed representations. Neither an embedding similarity metric nor syntactic validity constitutes a proof of behavioral correctness. A predicted action must be replayed against an exact oracle or independently checked environment.

A model which reduces prediction loss but fails to improve multi-step control is not promoted. A model which generates more tokens/second but fewer verified edits per wall-time is also not promoted.

## 5. Data-generating process and evaluation discipline

Begin with **small exact state-transition worlds**, not SWE-bench: finite Boolean/arithmetic state, conditional actions, hidden variables, ordered effects, branching, bounded loops, action sequences, typed code edits, and optional partial observability. Generate observations and hidden truth separately; a candidate model must not access the hidden simulator state. Sample separate IID, compositional OOD, novel-object, long-horizon OOD, and shifted-environment splits, hashed before training.

For each study, freeze generator version, seeds, dataset hashes, architecture configs, training budget, prompt/representation, held-out split, acceptance criteria and negative controls. Report per-seed outcome counts, multiple seeds (at least five where practical), **paired 95% confidence intervals**, OOMs, timeouts, training/validation cost, peak GPU MiB and measurement conditions. Equal parameter budgets and equal FLOP/time comparisons are separate analyses; do not claim they are interchangeable.

For predictive models, primary outcome is **held-out multi-step goal success per budget**, with secondary one-step error, semantic validity, effective embedding rank, action sensitivity, calibration, planning exploit rate, latency, energy and retained competence. For CEGAR, track proof classification and concrete witness reproduction. For FabricO11y, measure false attributions under known loss/reorder. For Nomos, measure no mutation on indeterminate evidence, safe convergence and idempotence.

All representation revisions and developmental memory must be versioned and replayable. Train/replay/validate/promote or roll back under immutable parent identity. A 'forgetting' experiment may intentionally discard samples, but it must report the retained-competence cost instead of assuming any pruning factor is a win.

## 6. Project-specific research boundaries and contracts

| Project | Research focus | Invariant that must remain independent |
|---|---|---|
| **Tesseract** | Latent transition world models, non-AR typed decoding, replay/ontology revision, memory and model-life-cycle | Learned model output has no execution authority; only held-out evidence can promote competence |
| **Metron** | Human-language-to-typed-intent, bounded planning, tool admission, durable execution and receipt attribution | An inferred requirement is not a user requirement; no model output grants tools |
| **CEGAR** | Rust property checking, counterexample-guided refinement, bounded/verus/Kani/SMT checker interfaces | `Tested` and `Unknown` must never be misrepresented as `Proved` |
| **FabricO11y** | Causal evidence, ingestion bounds, corrections/retractions, completeness-aware claims | Collection gaps and late arrivals cannot masquerade as global truth |
| **Nomos** | Canon/Conditions, variance/indeterminate assessment, safe plan DAG, simulated host convergence | Indeterminate is not Variance; no infrastructure mutation without explicit separate authorization |

Potential future contracts are `TaskContract`, `CandidateTrajectory`, `AssuranceReport`, `EvidenceEnvelope`, `ReconcileSimulation`, `LearningTrial` and `ExperimentReceipt`. These are **versioned data schemas**, not transitive Rust crate dependencies or authorization tokens. Integrations stay simulated/read-only until their independent project owners explicitly approve later use.

## 7. Preregistered experiment cards

### X-00 | Hardware | Can an isolated CUDA worker be hard-limited to 4096 MiB on the target Fedora laptop?

- **Priority / phase:** `P0` / `P0`. **Device:** GPU required. **Dependencies:** `none`.
- **Control / baseline:** No configured cap, observe only
- **Treatment:** Configured supported MPS v3 or MPS client hard ceiling
- **Fixed controls:** same GPU, driver, env; preflight warmed CUDA context; isolated worker
- **Measurements:** peak GPU memory; attempted 4097MiB allocation outcome; CUDA OOM; CPU RSS
- **Promotion gate:** Hard-limit crossing must fail; otherwise record unsupported and block strict-budget GPU trials
- **Falsifier / reason to stop:** Allocation succeeds above 4096MiB or limit only works in different GPU process

### X-01 | Hardware | Which Rust training backend is numerically correct and usable under the cap?

- **Priority / phase:** `P0` / `P0`. **Device:** GPU required. **Dependencies:** `X-00`.
- **Control / baseline:** CPU exact reference kernels
- **Treatment:** Burn/CubeCL CUDA vs Candle CUDA with identical small operations
- **Fixed controls:** shape, seed, precision, batch, optimizer, compile state
- **Measurements:** forward max/mean error; gradient error; peak MiB; failure rate; step time
- **Promotion gate:** Both forward and gradient parity within prereg tolerances, zero cap violation; select speed after correctness
- **Falsifier / reason to stop:** Backend missing op, compiled training fails, allocation overrun or unacceptable drift

### X-02 | Data | Can we generate nonleaky, exact transition traces with graded difficulty?

- **Priority / phase:** `P0` / `P0`. **Device:** CPU oracle + optional GPU consumers. **Dependencies:** `none`.
- **Control / baseline:** Hand-authored fixtures
- **Treatment:** Deterministic grammar, interpreter/oracle and structured state traces
- **Fixed controls:** freeze grammar, action alphabet, split keys before experiments
- **Measurements:** exact replay rate; disjointness; OOD novelty; generator coverage
- **Promotion gate:** 100% deterministic replay and split uniqueness on audit corpus
- **Falsifier / reason to stop:** Replayed state differs, hidden generator leakage

### X-03 | Tesseract | Does action-conditioned JEPA improve multi-step transfer versus classical dynamics?

- **Priority / phase:** `P1` / `P2`. **Device:** GPU required <=4096MiB. **Dependencies:** `X-00;X-01;X-02`.
- **Control / baseline:** Tabular, recurrent MLP/GRU and matched-capacity transition model
- **Treatment:** Encoder + action predictor with collapse prevention
- **Fixed controls:** same data, 5 seeds, parameter and training FLOP envelope, fixed held-out worlds
- **Measurements:** goal success at horizons 1/3/5/10; OOD rollout error; calibration; rank
- **Promotion gate:** Paired 95% CI lower bound >0 for goal-success improvement AND no material safety regression
- **Falsifier / reason to stop:** Better one-step loss but no planning lift or collapsed slow features

### X-04 | Tesseract | Does masked typed denoising beat equivalent autoregressive editing?

- **Priority / phase:** `P1` / `P2`. **Device:** GPU required <=4096MiB. **Dependencies:** `X-00;X-01;X-02`.
- **Control / baseline:** AR micro-decoder and deterministic grammar fixer
- **Treatment:** Bidirectional masked structure/token editor with 4/8/16/32 steps
- **Fixed controls:** same training samples, same target vocabulary, wall-time/compute budget matched
- **Measurements:** compiler validity; behavioral pass; edit locality; p95 latency; GPU MiB; energy
- **Promotion gate:** Higher functional pass rate at same wall-time OR same pass rate with lower total compute
- **Falsifier / reason to stop:** Speedup only in tok/s metric but time-to-valid-edit or correctness loses

### X-05 | Tesseract | Does discrete flow matching improve convergence at equal budget?

- **Priority / phase:** `P2` / `P3`. **Device:** GPU required <=4096MiB. **Dependencies:** `X-04`.
- **Control / baseline:** Best masked model from X-04
- **Treatment:** Discrete-flow path with shared encoder and budget
- **Fixed controls:** same data, tokenizer/IR, parameter count, passes, seeds
- **Measurements:** steps-to-valid, functional pass, calibration, memory
- **Promotion gate:** Better Pareto frontier in correctness/latency and no stability loss
- **Falsifier / reason to stop:** Only improves token likelihood, not correctness; extra GPU memory

### X-06 | Tesseract | Does an EBM ranking head provide real counterexample-resilient planning value?

- **Priority / phase:** `P2` / `P3`. **Device:** GPU required <=4096MiB. **Dependencies:** `X-02;X-03`.
- **Control / baseline:** Cheap deterministic ranker and random/reward model
- **Treatment:** Energy ranker trained on feasible/impossible trajectories
- **Fixed controls:** same candidate list and verifier calls, fixed compute
- **Measurements:** top-1 feasible trajectory; planning success; exploit rate; score calibration
- **Promotion gate:** Improvement survives adversarial invalid candidates and held-out environment shift
- **Falsifier / reason to stop:** Energy minimized by infeasible transitions or requires >budget search

### X-07 | Tesseract | Does the JEPA+masked hybrid outperform both independent constituents?

- **Priority / phase:** `P2` / `P3`. **Device:** GPU required <=4096MiB. **Dependencies:** `X-03;X-04`.
- **Control / baseline:** Best individual X-03 and X-04 candidates
- **Treatment:** Latent goal conditioning into typed denoising
- **Fixed controls:** total parameter, total training FLOP, inference time and memory matched
- **Measurements:** behavioral pass, goal success, latency, energy, peak MiB
- **Promotion gate:** Non-overlapping gain in primary utility with paired CI >0; otherwise do not integrate
- **Falsifier / reason to stop:** Added complexity yields no attributable benefit

### X-08 | Tesseract | Can developmental replay improve retention without test leakage?

- **Priority / phase:** `P1` / `P3`. **Device:** GPU training and CPU journal. **Dependencies:** `X-02;X-03`.
- **Control / baseline:** Frozen model and FIFO-only replay
- **Treatment:** Evidence-linked selected replay with revision promotion and rollback
- **Fixed controls:** identical drift schedule and retained held-out slices
- **Measurements:** retention after N updates, transfer improvement, revision corruption checks
- **Promotion gate:** Retained competence non-regression within prereg tolerance and new-task gain
- **Falsifier / reason to stop:** Forgetting, leakage, inability to rollback byte-equivalent prediction

### X-09 | CEGAR | Can a Rust verification report distinguish proofs from tests, unknown and refutation?

- **Priority / phase:** `P1` / `P2`. **Device:** CPU solver within bounded worker. **Dependencies:** `X-02`.
- **Control / baseline:** Simple unit-test results
- **Treatment:** SMT/Kani/Verus abstraction and witness reports
- **Fixed controls:** fixed bug corpus, checker versions, budgets and spec hashes
- **Measurements:** sound verdict classification, witness replay, timeout and scope coverage
- **Promotion gate:** No tested-only result labels as Proved; all counterexamples reproducible
- **Falsifier / reason to stop:** Unsound proof label, spurious witness not identified

### X-10 | FabricO11y | Does scoped completeness reduce false causal conclusions under telemetry loss?

- **Priority / phase:** `P1` / `P2`. **Device:** CPU stream. **Dependencies:** `X-02`.
- **Control / baseline:** Naive trace order attribution
- **Treatment:** Completeness-aware evidence views with retractions and unknowns
- **Fixed controls:** same synthetic event streams with controlled loss/reorder/corrections
- **Measurements:** false positive rate, false negative rate, unknown rate, attribution accuracy, memory
- **Promotion gate:** Lower false claims under equal evidence and bounded overhead
- **Falsifier / reason to stop:** Closure asserted when required source known missing

### X-11 | Nomos | Can simulated Canon convergence remain safe under partial observations?

- **Priority / phase:** `P1` / `P2`. **Device:** CPU simulation. **Dependencies:** `X-02`.
- **Control / baseline:** Basic deterministic reconciler
- **Treatment:** Plan check + obligations + fault/restart injection
- **Fixed controls:** same seeded host simulator, actions and failure schedule
- **Measurements:** unsafe actions, converged runs, no-op second run, recovery steps
- **Promotion gate:** 0 unsafe known violations, no mutation on Indeterminate, verified eventual convergence in feasible cases
- **Falsifier / reason to stop:** Any mutation from Indeterminate or infinite oscillation

### X-12 | Metron | Can typed intent/admission raise coding acceptance without granting extra authority?

- **Priority / phase:** `P1` / `P3`. **Device:** CPU harness + optional GPU Tesseract proposer. **Dependencies:** `X-09`.
- **Control / baseline:** Baseline bounded scripted harness
- **Treatment:** Frozen requirement-to-contract extraction and independent assurance routing
- **Fixed controls:** same tasks, tool permissions, model, budgets and verifier
- **Measurements:** accepted correct patch, policy violation, ungrounded requirement, retries, cost
- **Promotion gate:** Lower violation rate without worse accepted-task yield beyond prereg tolerance
- **Falsifier / reason to stop:** Untrusted model content changes effect grants or modifies acceptance post hoc

### X-13 | CrossProject | Does pairwise integration help beyond standalone systems?

- **Priority / phase:** `P2` / `P4`. **Device:** GPU + CPU as needed. **Dependencies:** `X-03;X-04;X-09;X-10;X-11;X-12`.
- **Control / baseline:** Standalones under same workload
- **Treatment:** Tesseract->Metron proposer, CEGAR->Metron evidence, Nomos->Fabric evidence via adapters
- **Fixed controls:** no shared code internals, versioned interface, frozen workload
- **Measurements:** end-to-end success, incident rate, latency, resource cost, provenance completeness
- **Promotion gate:** At least one independently reproduced material gain with no new authority violations
- **Falsifier / reason to stop:** Benefit disappears when extra compute matched or creates unclear ownership

## 8. Dependency-aware research roadmap

Do not execute steps without dependency closure. A result that contradicts an architecture preference is preserved as a negative result and updates the graph.

### W-00 | P0 | Scope and epistemic freeze
**Deliverable:** Approve exact research questions, non-implementation boundary, hardware cap, graph schema and falsification rules  
**Prerequisite:** none. **Entry:** Current user request + research sources  
**Exit evidence:** No unresolved interpretation of model vs harness responsibility.

### W-01 | P0 | Host qualification protocol
**Deliverable:** Hardware profile template, GPU hard-cap/driver/MPS candidate test specification  
**Prerequisite:** W-00. **Entry:** W-00  
**Exit evidence:** Cap experiment X-00 can be run with clear pass/fail; local support remains open.

### W-02 | P0 | Reproducible test-world specification
**Deliverable:** Typed state/action grammar, exact transition oracle, dataset license and split freeze  
**Prerequisite:** W-00. **Entry:** W-00  
**Exit evidence:** Deterministic replay, OOD split and negative controls specified.

### W-03 | P1 | Compiler and architecture decision record
**Deliverable:** Burn/Candle benchmark plan, CPU parity, exact memory accounting and numerical tolerance  
**Prerequisite:** W-01. **Entry:** W-01  
**Exit evidence:** Backend selection contingent on X-01, not fashion.

### W-04 | P1 | Baseline matrix
**Deliverable:** Matched classical, AR, recurrent and exact symbolic baselines with audit protocol  
**Prerequisite:** W-02. **Entry:** W-02  
**Exit evidence:** Fair baseline training compute, splits and seeds defined.

### W-05 | P2 | Independent post-AR trials
**Deliverable:** JEPA, masked editing, flow/EBM challengers as separately attributable experiments  
**Prerequisite:** W-03;W-04. **Entry:** W-03;W-04  
**Exit evidence:** X-03/X-04 passed or rejected explicitly; every negative result retained.

### W-06 | P2 | Formal/evidence/control simulations
**Deliverable:** CEGAR verifier, Fabric incompleteness and Nomos convergence experimental designs  
**Prerequisite:** W-02. **Entry:** W-02  
**Exit evidence:** Property and counterexample test corpora frozen before results.

### W-07 | P3 | Memory, transfer and hybrid ablations
**Deliverable:** Replay/retention and paired JEPA+masked hypothesis tests  
**Prerequisite:** W-05. **Entry:** W-05  
**Exit evidence:** Only promoted by independently evaluated multi-step gains.

### W-08 | P3 | Metron typed-task and assurance trials
**Deliverable:** Untrusted-intent extraction contract and authority-sensitive acceptance protocol  
**Prerequisite:** W-06. **Entry:** W-06  
**Exit evidence:** Agent authorization unchanged by model suggestion; acceptance improvement measured.

### W-09 | P4 | Optional interface qualification
**Deliverable:** Pairwise adapter schemas, contract compatibility and authority proof obligations  
**Prerequisite:** W-05;W-06;W-08. **Entry:** W-05;W-06;W-08  
**Exit evidence:** Interfaces survive schema fuzzing and independent owner review.

### W-10 | P4 | Architecture evidence review
**Deliverable:** Decision report with negative results, confidence intervals, Pareto frontier and pivot triggers  
**Prerequisite:** W-09. **Entry:** W-09  
**Exit evidence:** Recommendation follows the observed data rather than predetermined hybrid choice.

## 9. Monorepo layout (PROPOSAL ONLY)

```text
post-ar-research/                 # future repo, NOT created
├── knowledge/
│   ├── graph/                    # canonical property graph, schema, source IDs
│   ├── claims/                   # provenance, contradictions, evidence revisions
│   └── decisions/                # ADRs, pivot triggers, negative findings
├── protocols/
│   ├── hardware/                 # X-00 GPU cap qualification
│   ├── evaluation/               # prereg, splits, statistics, reproducibility
│   └── interfaces/               # versioned data schemas, no authority imports
├── tracks/
│   ├── tesseract/                # model families, objectives and decoder hypotheses
│   ├── metron/                   # typed intent/harness authority experiments
│   ├── cegar/                    # assurance and counterexample semantics
│   ├── fabrico11y/               # evidence and completeness experiments
│   └── nomos/                    # safe simulated convergence
├── datasets/                     # manifests and frozen splits (when authorized)
├── experiments/                  # X-00 through X-13 plans and results
├── results/                      # append-only experiment receipts
└── reviews/                      # independent replication and human gate
```

No production repo code is vendored, imported or rewritten. At most, future adapters consume versioned snapshots of external artifacts.

## 10. Critical risks and protective experiments

- **K-001: Latent semantic aliasing.** Distinct execution states collapse onto similar latent features, hiding discrete invariant violations.
- **K-002: Model exploitation.** Planner learns trajectories that succeed in surrogate but are infeasible in exact simulator.
- **K-003: Masking speed illusion.** Parallel tokens still need repeated global passes; low-end GPU may perform worse than AR.
- **K-004: Data leakage.** Synthetic templates or held-out states overlap training; apparent transfer is memorization.
- **K-005: GPU allocation overrun.** CUDA context, kernels, optimizers and allocations exceed cap; NVML read races.
- **K-006: Unsound verifier claims.** Tests or bounded checks are incorrectly presented as proof; assumption weakening.
- **K-007: False telemetry closure.** Watermark incorrectly marks missing causally relevant sources complete.
- **K-008: Authority bleed.** Model/verifier telemetry improperly grants tool or infrastructure mutation rights.
- **K-009: Continual learning regression.** Online model updates forget earlier competence or absorb poisoned observations.
- **K-010: Benchmark mismatch.** Comparing 7B H100 throughput to tiny 4GiB laptop results leads to false conclusions.
- **K-011: Dependency coupling.** New monorepo directly links live project internals and destroys independent ownership.
- **K-012: Overengineering before causal evidence.** Large hybrid architecture conceals which component produces any gain.

## 11. Decision journal and pivot triggers

- **D-001 (accepted): Object of development.** Preferred: One research-only monorepo plan; leave production repos unchanged. Alternative: Merge current five projects into one implementation. Rationale: Independent scientific comparisons require boundary stability. Pivot: Only revisit if proven integration cannot use stable schemas.
- **D-002 (accepted): Tesseract identity.** Preferred: Trainable model + runtime/memory architecture. Alternative: Coding-orchestration-only workspace. Rationale: User correction; separate from Metron tool orchestration. Pivot: If data proves only symbolic approaches work, retain model research but change representation.
- **D-003 (provisional): Model architectural favorite.** Preferred: No irreversible choice; JEPA, masked and classical baselines first. Alternative: Pre-commit to JEPA+diffusion hybrid. Rationale: Causal attribution needs isolation and matched compute. Pivot: Promote only if X-03 and X-04 each pass, then X-07.
- **D-004 (accepted): GPU execution policy.** Preferred: GPU first-class and strictly <=4096 MiB; CPU oracle. Alternative: CPU-first with GPU added later. Rationale: Latest instruction establishes GPU as required backend. Pivot: If device cannot enforce hard ceiling, no strict-budget GPU experiment until alternative qualification.
- **D-005 (provisional): Training stack.** Preferred: Rust 1.100, Burn/Candle qualification gate. Alternative: Assume a single framework before profiling. Rationale: Backend choice depends on numerical/allocator/device evidence. Pivot: Reject failing backend under X-01.
- **D-006 (provisional): Benchmark selection.** Preferred: Tiny exact transition worlds -> OOD loops/structures -> code repair. Alternative: Begin directly at SWE-bench Verified. Rationale: Large benchmarks conflate model competence with harness capability on 4 GiB. Pivot: Advance only after exact-world metrics and resource gates pass.
- **D-007 (accepted): Assurance semantics.** Preferred: Proved/Refuted/Tested/Unknown, property scope and evidence. Alternative: Binary safe/unsafe/energy score. Rationale: Proof is limited to the specified property and verifier assumptions. Pivot: Upgrade classifications only after independently reproduced proof soundness.
- **D-008 (accepted): Telemetry epistemics.** Preferred: Scoped completeness + Unknown with correction path. Alternative: Global complete/incomplete boolean. Rationale: Source coverage and causality are not equivalent. Pivot: Allow global claim only with closed-world assumptions.
- **D-009 (provisional): Model updates from telemetry.** Preferred: Quarantine->curate->train->validate->promote. Alternative: Immediate runtime-triggered self-training. Rationale: Poisoning, partial observation and retention risks. Pivot: Consider online updates only after X-08 passes repeated shifts.
- **D-010 (accepted): Monorepo external interface.** Preferred: Versioned data contracts and simulated adapters. Alternative: Direct Rust crate dependencies on production project internals. Rationale: Prevents coupling and version drift. Pivot: Promote actual integration only after X-13 and independent approvals.

## 12. Primary research and repository source registry

The following bibliography mirrors the graph's `SOURCES` registry. Citations indicate what a source reports; they do not imply that its benchmark has been replicated on the Fedora Blade.

- **S-U01** (user_supplied, 2026): User-supplied Gemini Carbon synthesis. Research hypotheses, cited paper claims and four-project architecture. Caveat: User-provided text is not independent validation; contains markup corruption and gaps.
- **S-U02** (connected_doc, 2026): World Model Coding Architecture Synthesis. [source](https://docs.google.com/document/d/1w-kqF1CLBZMTs9U8a57ZoMgNOOBQxmdy7ZddDIn1xsE/edit) Earlier research draft. Caveat: Do not treat proposed contracts or benchmark transfers as proven.
- **S-R01** (project_repo, 2026): Tesseract develop branch README and findings. [source](https://github.com/kmosoti/Tesseract/tree/develop) Existing experimental architecture and validation. Caveat: Research baseline; not the eventual post-AR model.
- **S-R02** (project_repo, 2026): Metron develop branch architecture. [source](https://github.com/kmosoti/Metron/tree/develop) Agent/harness separation, authority and bounded effects. Caveat: Do not redefine Metron as a model training architecture.
- **S-R03** (project_repo, 2026): FabricO11y develop branch architecture. [source](https://github.com/kmosoti/FabricO11y/tree/develop) Linux sensory plane and causal evidence. Caveat: Treat documented crate behavior separately from experimental completeness ideas.
- **S-R04** (project_repo, 2026): CEGAR current repository. [source](https://github.com/kmosoti/CEGAR) Verification scaffold. Caveat: Minimal implementation; most proposed algorithms are not built.
- **S-R05** (project_repo, 2026): Nomos main project specification. [source](https://github.com/kmosoti/Nomos/blob/main/docs/PROJECT-SPEC.md) Canon, Conditions, Cell/Loom/Warp, safety and convergence. Caveat: Do not conflate Nomos host authority with Metron tool authority.
- **S-P01** (primary_paper, 2025): CWM: An Open-Weights LLM for Research on Code Generation with World Models. [source](https://arxiv.org/abs/2510.02387) Execution-grounded model trajectories. Caveat: CWM remains dense decoder-only autoregressive; benchmark needs matched protocol.
- **S-P02** (primary_paper, 2025): LeJEPA: Provable and Scalable Self-Supervised Learning Without the Heuristics. [source](https://arxiv.org/abs/2511.08544) Representation regularization via SIGReg. Caveat: No general guarantee of discrete code semantic preservation.
- **S-P03** (primary_paper, 2025): LLM-JEPA. [source](https://arxiv.org/abs/2509.14252) Paired-view latent prediction in LLMs. Caveat: Experiments do not establish non-AR decoding.
- **S-P04** (primary_paper, 2026): ER-JEPA. [source](https://arxiv.org/abs/2609.36952) Experience replay for JEPA alignment. Caveat: External data regime; avoid asserting lifelong-learning capability.
- **S-P05** (primary_paper, 2026): One-Step Prediction Fidelity Is a Poor Proxy for Planning Performance in JEPA World Models. [source](https://arxiv.org/abs/2610.19375) Fidelity-planning mismatch. Caveat: Study evaluates particular world models and environments.
- **S-P06** (primary_paper, 2026): Constrained Code Generation with Discrete Diffusion. [source](https://arxiv.org/abs/2605.16829) Constraint-aware non-causal denoising. Caveat: In-paper speed and quality are not laptop throughput guarantees.
- **S-P07** (primary_paper, 2024): Discrete Flow Matching. [source](https://arxiv.org/abs/2407.15595) Discrete distribution paths and parallel generative learning. Caveat: Comparative coding capabilities vary with scale and benchmark.
- **S-P08** (primary_paper, 2026): KVerus. [source](https://arxiv.org/abs/2605.03822) Dependency-aware Rust proof retrieval and repair. Caveat: Proof success requires exact toolchain and benchmark matching.
- **S-P09** (primary_paper, 2026): ConVer. [source](https://arxiv.org/abs/2605.27051) Compositional verification and CEGAR/CEGIS. Caveat: C benchmarks and tool budgets do not transfer directly to Rust.
- **S-P10** (primary_paper, 2022): DBSP: Automatic Incremental View Maintenance. [source](https://arxiv.org/abs/2203.16684) Streaming changes and retractions. Caveat: Do not infer complete real-world observation from closed source watermark.
- **S-P11** (primary_paper, 2025): V-JEPA 2. [source](https://arxiv.org/abs/2506.09985) Action-conditioned latent world-model planning. Caveat: Robotics performance not a coding-generation benchmark.
- **S-P12** (primary_paper, 2026): Debugging code world models. [source](https://arxiv.org/abs/2602.07672) Long-horizon state tracking and trace compression. Caveat: Highlights downstream failure mechanisms.
- **S-T01** (project_docs, 2026): Burn Rust training / CUDA backend. [source](https://github.com/tracel-ai/burn) Rust training/inference with CUDA, autodiff and CPU backends. Caveat: Version and GPU-memory behavior require a local spike.
- **S-T02** (project_docs, 2026): Candle Rust tensor framework. [source](https://github.com/huggingface/candle) Alternative Rust CUDA tensor/autograd stack. Caveat: No assumption of model, custom ops or CUDA build compatibility.
- **S-T03** (vendor_primary, 2026): NVIDIA MPS device memory limits. [source](https://docs.nvidia.com/deploy/mps/595/when-to-use-mps.html) MPS per-client allocation ceilings. Caveat: Hardware/driver/daemon compatibility and memory-accounting scope must be tested.
- **S-T04** (vendor_primary, 2026): NVIDIA MPS v3 memory partitioning. [source](https://docs.nvidia.com/deploy/mps/620/mpsv3-memory-partitioning.html) cgroup v2 hard and soft limits for GPU memory. Caveat: CUDA 13.4+, appropriate kernel, driver, privilege and device support required; unverified on target machine.
- **S-T05** (vendor_primary, 2026): NVIDIA CUDA driver memory management. [source](https://docs.nvidia.com/cuda/archive/13.4.2/cuda-driver-api/cuda_driver_api/group__CUDA__MEM.html) Free-memory reporting and managed allocation semantics. Caveat: Free memory readings race other allocations, not a guaranteed quota.
- **S-T06** (standard, 2026): OpenTelemetry GenAI semantic conventions. [source](https://opentelemetry.io/docs/specs/semconv/gen-ai/) Agent/model telemetry semantics. Caveat: Semantic conventions evolve; pin versions and sensitive fields.

## 13. Deliverable gate

This planning artifact is complete if its graph has unique IDs and resolving edges, the source registry differentiates primary evidence and supplied claims, every major architecture has a decisive experiment and failure criterion, the GPU hard-cap gate is explicit, and the five projects retain distinct ownership. **No local 4 GiB GPU enforcement or model performance has been measured in this work.**

