# Research boundaries and decision records

The [local research dossier](local-benchmarks/README.md) defines the active six-track program. The ownership table below describes the source studies that supplied the initial evidence.

## Ownership

| Area | Owns | Shares with other studies |
| --- | --- | --- |
| Hardware qualification | Worker isolation, hard-cap enforcement, backend parity, and resource accounting | Qualification evidence tied to a device, driver, CUDA environment, and worker configuration |
| Transition-world benchmark | Exact semantics, generator, observation projection, and split assignment | Versioned task and observation artifacts for candidates, and replay evidence for evaluators |
| Tesseract | Model training, inference, replay, and representation revisions | Candidate outputs and results against frozen evaluators |
| CEGAR | Property checks, counterexamples, and assurance scope | Scoped outcomes distinguishing `Proved`, `Refuted`, `Tested`, and `Unknown` |
| FabricO11y | Collection bounds, corrections, and scoped completeness | Evidence with provenance and explicit gaps |
| Nomos | Simulated convergence under partial observations | Simulation traces and outcomes, with indeterminate cases recorded separately |
| Metron | Typed intent, bounded plans, and simulated admission | Proposed intents, provenance, and admission outcomes |

Track interfaces are versioned research artifacts. Keep each track’s internal design with its experiments. Put a method here once two studies need the same definition or evaluation rule. The evaluator owns hidden simulator truth. Candidate models receive their declared observations and submit proposals for independent scoring. Evidence and model output carry no execution authority. Cross-track integrations use simulated or read-only boundaries as specified in the [source plan](../source/Post-AR%20Experiment%20Plan.md#6-project-specific-research-boundaries-and-contracts).

## Evidence and decisions

- Cite the source ID and its scope for each externally reported finding. Record local measurements with the run ID and exact inputs. Keep hypotheses and unresolved interpretations explicit.
- Link design decisions to the experiment IDs and evidence that bear on them. Record the selected approach, a credible alternative, and the observation that would reopen the decision.
- Keep negative and inconclusive results with the study that produced them. A change to an acceptance criterion or evaluator gets a new protocol revision.
- Match workload, evaluator, and budget before comparing treatments. Report matched-parameter and matched-compute results separately. Include per-seed outcomes, uncertainty, and failed attempts when making a comparative claim.

## Open decisions

| Decision | Status | Evidence needed |
| --- | --- | --- |
| Shared-host operation | One low-priority worker, up to 16 GB aggregate host RAM, zero swap and unlimited CPU bandwidth | Record actual controls with each run and yield to foreground work |
| Hard GPU enforcement | The earlier R620 profile qualified 1,792 MiB. The 4 GB allocation uses its own current-boot qualification. | Bind the measured cap to a current-boot gate and repeat qualification after a material change. |
| Training backend | Candle led on warmed training time for the frozen 32-example transition workload. Burn used less memory and finished the short end-to-end worker runs sooner. | Use Candle for the first sustained model campaign. Remeasure if the workload or backend changes. |
| Benchmark readiness | The capacity-matched release replayed 6,548 traces in 621 disjoint task groups. | Keep matched and shifted results separate in model comparisons. |
| Model architecture | The lookup table and grammar fixer led the five-seed held-out comparisons. | Test a new hypothesis on development cases before reopening either candidate. |
| Harness refinement and symbolic retrieval | Synthetic qualification scored 24/24 in both arms. Exploratory adaptation reached 2/2 in all arms with unequal realized cost. | Independent questions, matched-budget ablations and supported answers determine which method to retain |

The [knowledge base](../knowledge/README.md) links each reviewed finding to its source and scope. The [active plan](../experiments/README.md) applies those findings to the shared workstation.

The [pretrained representation study](../experiments/public-models/weight-space-reuse.md) defines
the donor choices, scope of weight interventions and controls for the
first typed readout.
