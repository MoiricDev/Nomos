# Violet experiment plan

[X-32 · Shared event lifecycle](X-32/README.md) coordinates independent video-claim and native Rust verification through one replayable state machine. [Measured results](X-32/result.md)

[X-12 · Simulated coding admission](X-12/result.md) checks whether per-task grant and receipt bindings preserve working Rust proposals while preventing effects outside their declared scope.

[X-17 · Paired Rust execution traces](X-17/traces/result.md) compares source-only learned representations on independently verified equivalents and near misses in held-out guard families.

[X-18 · Four-site Rust repair](X-18/edits/result.md) compares diffusion, masked and left-to-right editing with exact search under identical examples and verification.

[X-19 · Residual concept codes](X-19/codec/result.md) measures round-trip Rust behavior under learned residual codes, equal-rate flat controls and lossless typed packing.

[X-20 · Remembering route costs](X-20/feedback/result.md) tests floating-point and discrete feedback on independently verified weighted paths.

[X-05 · Filling executable edits in parallel](model-comparisons/release-schedules-result.md) measures six ways of releasing blanks from one shared masked model and checks the original grammar baseline.

[Repair proposals and goal ranking](model-comparisons/repair-handoff-result.md) checks whether a planner adds value to an editor's shortlist and measures separately how often the shortlist includes a better repair.

[X-06 · Ranking complete trajectories](X-06/trajectory-ranking/result.md) compares full hidden-state consistency with locally plausible steps under both rules of the finite simulator.

[X-08 · Learning new classes without forgetting old ones](X-08/continual-replay/result.md) evaluates three matched replay policies, a fixed readout diagnostic and byte-exact model and memory rollback.

[Checked handoffs for constraint solvers](reasoning-expedition/constraint-solver-review.md) reviews differential grounding, discrete reduction and phase-based search against the current implementations and evidence.

[X-29 · Testing the components of composite intelligence](X-29/README.md) records native runs, control comparisons, independent grades and revisions to the knowledge store.

[X-28 · General reasoning, memory and symbols](reasoning-expedition/README.md) maps seven architectural layers onto transfer evidence and preregisters three comparisons for grounded rules, causal inference, and long-horizon revision.

Violet's offline graph reasoning and compile-checked Rust replay reproduced both references and rejected both negative controls. The public fixtures qualify the local scoring path before candidate comparisons. The earlier transition-world benchmark independently replayed 6,548 traces with 621 disjoint normalized task groups. On that release, the lookup-table planner and grammar fixer led the five-seed held-out comparisons. [Independent replay](local-benchmarks/runs/terra-offline-v1/verification.md) · [Local benchmark dossier](../research/local-benchmarks/README.md) · [Results and gates](../workflow/ledger.json)

## Study sequence

The [ordered task ledger](../workflow/ledger.json) is the live queue. It carries the acceptance criterion and evidence for each study. The SQLite `study_plan` view exposes the same order together with the configured workstation policy. The 14 imported cards retain their original criteria and hardware assumptions in the `experiments` table. [Query guide](../knowledge/README.md)

- **Conversational holarchy on Metron (X-51).** Rohobaum tracks shared commitments while BARB maintains local source evidence. Both the explicit tracker and the action-conditioned BARB predictor passed 12/16 held conversations. The tracker remains the default. [Protocol](X-51/protocol.md) · [Results](X-51/result.md)
- **Stateful Conversational/Tool JEPA Brain & Library-Translator Bakeoff (X-50, `ready`).** Dependent on `X-46b` and closed `X-47`, wires Phase-0 (`0.00 CU`) persistent cross-turn `W_K` + live `TitansFastMemory` commits + `EnergyHead`/`Metron` pre-render chat routing + `C0b` no-JEPA `<= 3B` Q4 + `Metron` brutal baseline, then runs a staged Colab bakeoff (`<= 33.00 CU` Stage-1 / `<= 123.00 CU` max) between `Arm T1` (multi-layer `Gen-3` `GatedWorkspaceCrossAttn` Q4 AR translator) and `Arm T2` (`DLLM-JEPA` + `BD3-LM` cross-attended bidirectional block-diffusion translator from staged `open-dcoder-0.5B`), plus scoped `Probe T3` (`CALM K=4` `>= 99.5%` round-trip gate), before scoring `Custodian1024` and Stateful Multi-Turn Confirm within `<= 3,072 MiB` local VRAM. [Protocol](X-50/protocol.md) · [Architecture Mapping](../../barb/docs/THESIS_JEPA_NATIVE_DECODER_PATHS_2026.md)
- **Q-B.A.R.B. / UWM-JEPA Real-Valued MPS Multi-Hypothesis Belief State (X-49, `waiting`).** Dependent on `X-50`, layers real-valued $O(n d \chi^2)$ Matrix Product State multi-hypothesis belief tracking (`Arms D/F`) onto the `X-50` winning Stateful JEPA + Translator against matched classical probabilistic mixture (`Arm B` kill-switch) and deterministic `X-50` (`Arm C`) across partially observable multi-turn troubleshooting, ambiguous intent clarification, `Nomos`/`FabricO11y` transitions, and Rust repair (`Arm E` complex interference strictly gated on `D/F > B, C`). [Protocol](X-49/protocol.md) · [Architecture Mapping](../../barb/docs/RESEARCH_VECTOR_Q_BARB.md)
- **Capstone External & Stateful Generalization (X-48, `waiting`).** Dependent on `X-50` and `X-49`, evaluates the promoted Stateful JEPA + Translator (`A3–A5` + conditional `A6` MPS) against `A1b` (`C0b` no-JEPA brutal baseline) under `0700` physical grader separation on clean `ARC-AGI-1` (`396`), clean `ARC-AGI-2` (`116`), staged text-only `HLE` (`2,158` items, `342` multimodal quarantined), and a Held-Out Stateful Multi-Turn Conversation & Tool Suite (`N >= 64`). [Protocol](X-48/protocol.md)
- **B.A.R.B. V0.2 Option C `SoftPrefix` Colab Training (X-47, `not_promoted`).** Solved Burn `0.22.1` `vocab=151,936` `BF16` fusion CE corruption and `v4` chat collapse (`6.629 CU` Colab `L4`, `1,768.0 MiB` Blade VRAM, `0 B` KV growth, `3/3` vs `1/3` UNSAT on `public_h46a_6`), while falsifying shallow Layer-0 `SoftPrefix` + stateless turns for open multi-turn reasoning (`0/6` scenario wins); closed without spending `Custodian1024` and superseded by `X-50`. [Protocol](X-47/protocol.md) · [Result](X-47/result.md) · [Astra PI Prep](X-47/astra-pi-preparation.md) · [Subagent Manifest](X-47/astra-subagent-manifest.json)
- **B.A.R.B. V0.2 `0 CU` Pre-Flight & Real-Weight Staging (X-46 & X-46b, `complete`).** Qualified pure `Burn 0.22.1 + CubeCL 0.11.4` (`142–144 MiB` leak-free multi-turn, `1,820 MiB` real `ModernBERT`+`Qwen1.5B`), `SansIO-Bench-48` (`48/48` `rustc`), `Split::Train` `kmosoti/barb-experiences` (`overlap_audit == 0`), and `0700` `ARC-AGI-1/2` + `2,158` text-only `HLE` + `Custodian1024` staging. [X-46 Result](X-46/result.md) · [X-46b Result](X-46b/result.md)
- **Standalone intelligence modules (X-26).** Measure the native strengths and costs of public checkpoints, starting with XSum and TinyStories. [Protocol](intelligence-modules/protocol.md)
- **Checkpoint capability atlas (X-27).** Follow a measured capability back to its task, architecture component, and tested weights. [Frozen comparisons](capability-atlas/protocol.md)
- **Qwen weight-space programming (X-25).** Program one column in the final MLP, then measure how often parent, edited and control models complete a Rust program that passes its published tests. [Protocol and decision rule](public-models/wsp-rust/protocol.md)
- **Qwen weight surgery (X-24).** Measure what one directly edited weight changes in Rust operator selection and executable test outcomes. [Protocol and controls](public-models/rust-tune/protocol.md)
- **Composite Rust repair (X-23).** Test whether mixing edit sources rescues grammar misses and whether a source-blind selector recognizes them. [Campaign protocol and replay](composite/README.md)
- **Offline benchmark reference replay (X-21).** Both references matched their frozen outputs twice, and both deliberately incorrect controls scored mismatches. Terra independently repeated both results from the pinned revision. [Independent replay](local-benchmarks/runs/terra-offline-v1/verification.md)
- **Local comparisons (X-15–X-20).** Study recursive graph reasoning, energy-based reasoning, JEPA program representations, discrete diffusion for Rust synthesis, next-concept program modeling, and continuous latent reasoning. The first prospective comparisons pair tied graph refinement with a recurrent control and pairwise energy with a unary Rust repair ranker. [Local benchmark dossier](../research/local-benchmarks/README.md)
- **Engineering transfer (X-22).** Qualify each proposed external adapter against its upstream evaluation contract. A capability transfer also needs relevant candidate evidence and an independently checked engineering acceptance criterion. [External evaluation](../research/local-benchmarks/external-evaluation.md)

## Earlier research

- **Transition-world benchmark.** Use the released data and exact evaluator to compare models across matched and shifted conditions. The Harness² and symbolic GraphRAG study separately compares how research agents retrieve and use evidence.
- **CPU research.** Scoped verification distinguishes proved, tested, refuted and unknown properties. The missing-telemetry and incomplete-observation studies replay known omissions. The simulated intent study uses scoped verification fixtures to compare admission rules.
- **Model comparisons.** Multi-step planning compares latent prediction with lookup-table and recurrent controls. Structured editing compares masked repair with a grammar fixer and a small left-to-right model. Both require GPU qualification, backend parity, and the benchmark release.
- **Conditional follow-ups.** A planning result opens trajectory ranking and learning retention. An editing result opens the discrete-flow comparison. A hybrid requires both standalone models to pass. Cross-subsystem integration tests one pairwise interface after its constituent studies pass.

### Open decisions from the earlier studies

1. **Planning and editing follow-up.** Retain the lookup-table planner and grammar fixer. Require a distinct development hypothesis before a new comparison. Candle remains the selected backend for this workload. [Model findings](model-comparisons/README.md) · [Backend selection](X-01/README.md)
2. **Scoped verification and simulated admission.** The verifier produced a bounded proof, a replayable refutation, a tested claim and an unknown. These fixtures are ready for the simulated admission study. The incomplete-observation simulation passed its scoped checks. The telemetry-loss treatment tied the stronger control at matched coverage. [Scoped verification](X-09/README.md) · [Incomplete observations](X-11/README.md) · [Telemetry loss](X-10/README.md)
3. **Harness² and symbolic GraphRAG.** The synthetic retrieval study scored 24/24 in both arms. Use harder held-out cases and enforce the matched inference budget for the follow-up. [Exploratory results](X-14/qualification/exploratory/README.md)

## Measurement on a shared machine

Freeze the workload, source revision, dataset and evaluator hashes, seeds, budget, primary endpoint, decision threshold and negative control before comparisons. Pair candidates on the same cases and seeds. Alternate execution order in small blocks within the same workstation profile. Record cold build time independently of warmed step time. Report compute-matched and elapsed-time-matched comparisons separately.

Save work at bounded checkpoints. Record an interrupted attempt with its reason and expose it in the run counts. Resume from a verified checkpoint with its RNG and split identity, or rerun the **whole paired block** under comparable conditions. Keep timing samples taken during contention in a labeled stratum. Retain correctness failures, OOMs and timeouts. A short pilot can establish feasibility. A promotion claim needs the card's frozen outcome, paired uncertainty interval and seed plan, including five seeds for X-03. The Fedora profile sets ceilings of 4 GB VRAM and 16 GB aggregate host RAM. GPU admission depends on current-boot qualification of the configured allocation path. [Worker policy](../workflow/policy.json) · [Qualification procedure](X-00/README.md)

GPT-6.2 Astra at xhigh reasoning is the principal investigator for the local program. GPT-6.2 Sol implements and records measurements, GPT-6 Luna independently specifies expected behavior, and GPT-6.1 Terra verifies the pinned results. [Research workflow](../workflow/README.md)

Store run receipts under `experiments/<study>/runs/<run-id>/`. The local scorer uses `experiments/local-benchmarks/runs/`. Include the profile and effective limits, hardware and software versions, inputs, resource peaks, elapsed time, completion status, raw output identity, and the decision the evidence supports. Keep aggregate host-pressure readings sufficient for interpreting results. Email contents, browser sessions, work files, credentials and other harnesses' prompts are outside the research corpus.

## Roadmap correspondence

W-00 fixes ownership and falsifiers. W-01/W-02 prepare hardware and worlds. W-03/W-04 qualify a backend and freeze controls. W-05/W-07 cover separate model trials, ablations and retention. W-06/W-08 cover scoped evidence and simulated intent. W-09/W-10 review pairwise interfaces, replications and negative results. X-14 is a local research-methods pilot. Its results concern evidence retrieval and harness behavior. [Original roadmap and gates](../source/Post-AR%20Experiment%20Plan.md#8-dependency-aware-research-roadmap)
