# X-29 native architecture coverage

This register covers the architectures, named variants and named devices in the [seven X-28 layers](../../reasoning-expedition/README.md), plus locally pinned model bundles used as comparisons. Each row identifies the native task, the evidence state in X-29, and the smallest step that could change that state. A variant with several hardware or serialization formats has one capability row and separate artifact entries.

The register contains 182 rows. X-29 measured 52 rows and attempted one additional native endpoint. Another 30 rows carry prior Violet evidence. The 90 blocked rows give their specific reopening conditions, and nine rows describe research proposals.

| Layer | Coverage |
| --- | --- |
| 1 | [Weight geometry, arithmetic and binding](01-compute.md) |
| 2 | [Input granularity and detail preservation](02-representation.md) |
| 3 | [Inference dynamics and sequence state](03-dynamics.md) |
| 4 | [Learning objectives and credit assignment](04-objectives.md) |
| 5 | [Continual plasticity and memory](05-memory.md) |
| 6 | [Agency, causality and symbolic abstraction](06-agency.md) |
| 7 | [Physical substrates](07-substrates.md) |
| Local | [Additional checkpoints and controls](local-variants.md) |

- **X-29 measured** identifies a scored new bounded comparison or passing implementation checks.
- **X-29 runtime measured** identifies terminal timing and resource evidence with functional grading or broader capability still pending.
- **X-29 running** identifies a frozen dispatched, queued or grading-pending comparison. A terminal infrastructure failure remains evidence about admission.
- **X-29 attempted** identifies a terminal infrastructure or candidate failure that yielded no valid benchmark score.
- **Prior Violet** identifies an earlier measurement on the stated artifact and workload. Consult its own scope and preconditions.
- **Runnable queue** identifies an official code and task combination with a credible path on this workstation. Follow the row's artifact and runtime checks before counting a score.
- **Blocked** identifies a specific absent artifact, runtime or resource. **Research proposal** identifies a theory or design lacking an identified executable implementation and native task.

Reported file sizes for public Hugging Face releases describe the referenced revision's named weights or selected file. Per-file checksums, sizes and exact revision IDs live in [release metadata](release-metadata.json). An LFS digest is upstream metadata until fetched bytes are checked. The [Violet catalog](../../public-models/catalog.json) records the baseline bundles and their file digests. The 16 GB RAM and 4 GB qualified GPU limits are shared across one worker. CPU performance and GPU compatibility are separate admission questions. The layer rows distinguish official tasks, implementation diagnostics, past Violet tests and unresolved transfer claims. [Workstation policy](../../../workflow/policy.json) · [X-27 evidence](../../capability-atlas/README.md) · [Development protocol](protocol.md)

[Native results and retained attempts](development-results.md)

## Evidence for use and adoption

- Native controls identify several bounded effects. Carried RWKV-7 Pile state lowered next-token loss on six of eight texts, the exact set control beat all six short-fit Hopfield variants, and TRM first-tick outputs depended on the supplied reconstructed identifiers. Each result applies to its pinned checkpoint or implementation, fixture and budget. [Native readbacks](development-results.md)
- Some native checks left the proposed use unqualified. SmolVLM failed crossed-image admission, the five H3 pager policies produced zero grounded outputs, and all eight ARC-VSA attempts at the final runtime cap ended before a grid. LM1B Small, Medium and Large displayed empty strings across the scored seeds while their raw streams remained gradable. These outcomes identify the specific failed gate or tested operating limit. [Crossed-image result](../visual-control/pair-result.md) · [H3 readback](../h3/README.md) · [ARC-VSA attempts](development-results.md#arc-vsa-search) · [LM1B native scoring](../specialists/official/README.md)
- Rows marked **Runnable queue** identify feasible release and task paths awaiting execution. Rows marked **Blocked** identify the exact missing prerequisite for the named capability claim. Earlier X-29 replays preserve their original panel and distinguish rerun inference from new scoring. [Specialist replay](../specialists/README.md)

## Remaining release prerequisites

The V-JEPA 2 ViT-L 64-frame backbone needs a matching released head and probe-compatible fixtures for scored classification. Diffusion-LM's guided condition requires the matching classifier. ReProver proof evaluation requires the release-specific traced mathlib and premise index.
