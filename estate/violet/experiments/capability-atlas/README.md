# Capability atlas

Violet tests a specialist by giving it a question it was built to answer. For a code model the question can be which operator repairs a function. For a world model it can be what a physical scene will look like after an action. A task score tells whether the answer was useful. A controlled change inside the same model can identify which component affected that answer.

The study produced **46 observations across 20 local learned modules, a hosted model and an exact flow control**. Two of the 11 primary comparisons cleared the prespecified effect size and the correction for testing 11 hypotheses. CRAM's Sudoku coupling ranked the valid board first on 16/16 supplied pairs. Zeroing it tied all 16 pairs and the frozen tie rule returned 7/16 correct. LeWM beat persistence on 24/24 recorded future-state forecasts. The independent reader reconstructed all 11 decisions and documents which native calculations it replayed. [Astra's decisions and next experiments](decision.md) · [Family results](verification/family.json) · [Verification scope](verification/readback.md)

## What the experiments tell us

- **Prediction and action selection ask different questions.** LeWM predicted a future image representation more accurately than copying the last one on all 24 recorded PushT clips. When asked which of 24 recorded plans led to its target, it identified two. In a simulator with eight physically executed alternatives per reset, it selected the right plan for 121 of 128 rendered goals. A selector that could see the true pusher coordinates solved all 128. Only 29 branches moved the block by a pixel or more. This supports short-horizon visual prediction and a particular action-selection interface. Robust manipulation needs a separate endpoint. [Logged and simulated PushT results](latent/results.json)
- **A judge needs both a good candidate and a way to recognize it.** For the 12 Maze-Hard boards, HRM's four refinement depths produced a reference-matching path on nine. Its final depth already found all nine. EBR ranked five first on energy alone. A rule that checked path structure selected nine, with or without EBR. Breadth-first search independently found shortest paths on all 12, each differing from the published grid. A checker for “any shortest path” measures a different capability from a checker for copying one reference. [Candidate and selector breakdown](composition/README.md)
- **Weights can reveal exactly where two releases differ.** CODI's 124,439,808 aligned base values equal GPT-2 after conversion to CODI's BF16 storage precision. Its learned low-rank updates to 48 target matrices are measurable in their own right. This supplies an exact comparison for interventions. The contribution of an update to a particular answer still requires a behavioral test. [Aligned weights and independent replay](backbones/README.md)
- **Reference overlap can reward an ungrounded summary.** On eight XSum articles, NCM beat the visible lead sentence by 24.75 ROUGE-L points on average. Two readers independently found an unsupported detail in all eight NCM summaries. All eight lead sentences passed their source check. ROUGE-L measures how much of the reference word sequence was recovered. It cannot tell Violet whether a new name or factual claim came from the article. [Case-by-case grounding judgments](grounding/result.md)
- **Providing an operator and writing a whole Rust function are different capabilities.** Open-dCoder passed 24/30 two-choice repairs with the actual suffix. On eight separate MultiPL-E tasks, both models scored 0/8 under the frozen function-body interface. Qwen emitted complete definitions. Compiling those same tokens as full functions passed the original tests for `sum_product` and `string_xor`; all eight Open-dCoder body continuations failed to compile. This follow-up measured a formatting mismatch as well as the limits of a 128-token budget. [Operator choices](coding/README.md) · [Whole functions and exact-source replay](rust-generation/README.md)

## What the map covers

The frozen study covers 14 public release bundles. Several contain distinct task-trained models, and NCM stores its generator and tokenizer separately. Across 19 native module entries that makes 22 released weight files and 2,686 named tensors and buffers. The original inventory also records deterministic controls, old weight edits, hosted services and an analytic flow model. Each has its own entry and provenance. A separate 15th public release, the trained Text8 Edit Flow, adds 122 named inference tensors and 180,408,323 parameters. [Per-model checkpoint sizes](weights.md) · [Released weights and prior measurements](../intelligence-modules/README.md) · [Text8 release and intervention](editflow/README.md) · [Roadmap concepts and missing measurements](concepts/README.md)

| Specialist | What it receives and produces | What the experiment changes |
|---|---|---|
| NCM XSum, TinyStories, Sudoku | An article becomes a summary, a seed becomes a story, or clues become a grid using a task-specific release | Change an early or late learned scale head. Hold its codes fixed to test the decoder separately. |
| CRAM and EBR | Two configurations for the same graph, board or maze receive energy scores | Compare native scoring and controlled parameter interventions. Score whether valid configurations rank first and retain ties. |
| TRM and HRM | Repeated updates refine a proposed solution | Vary refinement depth and compare changes in the output against independently checked solutions. |
| Coconut and CODI | A text question produces a Boolean or numeric answer after six latent reasoning steps | Replace the internal feedback with zeros or rotate its coordinates while preserving its norm. |
| LeWM | Recent images and actions predict a future state | Compare true and alternative action sequences, persistence and retrieved goals. Test rendered goals separately in a physical simulator. |
| Qwen Coder and Open-dCoder | The two models choose between operators in a Rust function | Change ordered context, access to the suffix, or named parameters; run the resulting programs against published tests. |
| GPT-2 and Mamba | A sequence of text bytes receives a next-token likelihood score | Change one middle-layer output projection and its matched control. Score the same bytes across different tokenizers. |
| HRM with EBR | A refiner proposes maze paths and an energy model ranks the very same candidates | Compare both stages against the final refiner output, a topology check and the best available candidate. |
| Luna Low and the flow oracle | Hosted text generation and an exactly solvable discrete probability process | Grade the public text output at the service boundary. Enumerate exact transitions for the flow control. |
| Text8 Edit Flow | A corrupted token sequence becomes a ranked list of insertions, substitutions and deletions | Swap the insertion and deletion rate rows. Compare against a neighboring-token frequency model on the same legal edits. |

Numerical results apply to the cited checkpoint, task, inputs and inference settings. A changed tensor and a changed test score can justify a local causal finding when the controls replay. Removing an internal signal can identify a necessary computational step on a cohort. Merely executing a layer or sharing a tensor shape supplies a weaker kind of evidence. A general architectural advantage would require comparable training data, compute and independent fits. [Frozen experimental design](protocol.md)

## Find a component

Each observation in the [machine-readable map](map.json) identifies the native capability, tested site, evidence type, result and scope. Named parameters resolve to their exact stored path, shape, dtype, digest and original Fabric tensor page. Evidence from the same case can support several measurements. Counts of observations or stored elements do not measure intelligence.

From the Violet repository root, look up a module, tensor name or text from a finding. The committed map can be queried without loading model weights.

```bash
python3 experiments/capability-atlas/map.py find lewm-pusht
python3 experiments/capability-atlas/map.py find h.5.attn.c_proj.weight
```

On the research workstation, run `python3 experiments/capability-atlas/map.py check` to reconstruct every binding against the pinned tensor inventory and compare it to the committed map. The original [Fabric query interface](../intelligence-modules/observations/README.md) also searches tensors which were inventoried but never edited in this campaign.

The workstation publishes completed evidence files as immutable pages in FabricO11y `v0.1.0-alpha.2`. Astra can read these while other modules still run. The interim pivot records the observations available at its own cutoff. The final overview links the original pages, the paired statistical decisions and the historical weight inventory by report ID and digest. Each submission checks the canonical readback. [Interim pivot](pivots.json) · [Fabric release](https://github.com/kmosoti/FabricO11y/releases/tag/v0.1.0-alpha.2)

The final publication records the document and module report IDs. Its readback checks the bytes of each page against Fabric, reassembles the original documents, and verifies their local checksums. [Final Fabric overview and references](publication.json) · [Canonical readback proof](fabric-readback.json)

```bash
python3 experiments/capability-atlas/map.py stage-evidence --receipt /data/violet/public-models/capability-atlas-01/reviewed-documents.json experiments/capability-atlas/backbones/result.json
```
