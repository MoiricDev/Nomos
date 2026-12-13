# NCM weight and scale measurements

The parameter names in the experiment refer to the loaded model. The names in
the atlas claims include the checkpoint's enclosing `model.` key so they resolve
directly to the stored tensor and its checksum.

The three released bundles use a generator to produce discrete code arrays followed by a separately stored VQ-VAE tokenizer to reconstruct text or digits. For XSum the generator looks up the raw first 512 GPT-2 prefix IDs through the tokenizer's `encoder.wte.weight`, projects the embeddings into the generator, and starts code generation with learned queries. TinyStories starts from a code drawn from the published `inference/level0_unigram` and learns its first prediction at scale 1. Both text bundles score codes by a projected distance to the matching tokenizer codebook. Sudoku Easy uses a raw board prefix, a learned query at scale 0 and untied linear code heads. These initialization and head choices follow the pinned release configuration and implementation. [Upstream method](https://arxiv.org/abs/2610.14162) · [Pinned checkpoint release](https://huggingface.co/hazyresearch/ncm-checkpoints/tree/d342ce8aaea58830eef3b8ad473664673e41f692) · [Pinned head and prefix code](https://github.com/HazyResearch/ncm/blob/c70274273f489abc73832b2b98584a8483b6b203/models/next_concept.py)

Each arm uses eight fresh inputs and fixed release settings. The first and last generator-head interventions perturb one learned matrix by 25% in Frobenius norm. The tokenizer intervention perturbs one decoder MLP projection on exactly the same code arrays. The scale controls omit residual contributions after a chosen level while holding the final decoder input width constant. The [frozen protocol](protocol.md) specifies cases, thresholds and controls.

XSum uses official test rows 16–23 in stored order and the corresponding published references. Three of the eight articles exceed the 512-token input boundary. Sudoku Easy uses rows 16–23 of the published NCM test fixtures and grades shape, clue preservation, Sudoku constraints and exact published match. TinyStories uses eight unconditional seeds 101–108. [Pinned XSum test fixture](https://huggingface.co/datasets/EdinburghNLP/xsum/tree/7d4d486c2f8ef850b1a11aead99b894ff3dd7da9) · [Pinned NCM test fixtures](https://huggingface.co/datasets/hazyresearch/ncm-datasets/tree/6580ba41a4b0a976dde876fbe84d25327617b0e6)

## XSum summarization

The coarse generator head changed 549 code positions and 169 of 384 decoder IDs. The fine head preserved all earlier codes, changed 40 final-scale positions and changed 23 of 384 decoder IDs. Each arm intervened on a single 384 × 768 projection. The fixed-code decoder edit changed 53 of 384 raw IDs with three changed rendered summaries. Restoration reproduced all code arrays, IDs and summaries.

| Arm | Changed summaries | Raw IDs changed | ROUGE-L F1 | Paired Δ | Wins / ties / losses |
| --- | ---: | ---: | ---: | ---: | --- |
| Native | — | — | 38.44 | — | — |
| Lead | — | — | 13.69 | −24.75 | 1 / 0 / 7 |
| First head | 7 / 8 | 169 / 384 | 36.96 | −1.48 | 2 / 3 / 3 |
| Last head | 4 / 8 | 23 / 384 | 37.66 | −0.78 | 0 / 7 / 1 |
| Decoder | 3 / 8 | 53 / 384 | 37.08 | −1.36 | 0 / 6 / 2 |
| Restored decoder | 0 / 8 | 0 / 384 | 38.44 | 0.00 | 0 / 8 / 0 |
| Keep scale 0 | 8 / 8 | 312 / 384 | 20.14 | −18.30 | 1 / 0 / 7 |
| Keep through scale 4 | 8 / 8 | 199 / 384 | 35.19 | −3.25 | 2 / 1 / 5 |
| Keep through scale 7 | 8 / 8 | 81 / 384 | 36.76 | −1.68 | 0 / 5 / 3 |

The deltas compare each arm with the native score. The first two scale truncations crossed the frozen 3-point threshold. Each individual weight-edit arm stayed below it. The result supports a contribution of the omitted residual scales to reference overlap and demonstrates where coarse-head, fine-head and decoder sensitivity enters the pipeline.

In XSum case `35194738`, the released summary gives Bradbury's age as 76 and the first-head arm gives 86. The published reference gives 62. Keeping the native codes exact and changing the decoder instead also changes the surname in this example. A weight that affects the wording can therefore change factual claims as well as surface form. Reference overlap and decoder drift quantify different outcomes.

## TinyStories generation

The first learned head at scale 1 changed at least a quarter of the 128 raw positions in seven of eight seeds, crossing the frozen threshold. The final head at scale 11 and decoder edit crossed that threshold in zero seeds. Both head edits preserved the matched level-zero code for all eight seeds. The last-head edit also preserved every code through level 10, with all eight seeds changing at level 11. Native and edited stories retained all 128 raw decoder IDs after EOS and pad filtering on this panel.

| Arm | Changed stories | Raw IDs changed | Seeds with ≥25% drift |
| --- | ---: | ---: | ---: |
| First learned head | 7 / 8 | 615 / 1024 | 7 / 8 |
| Last head | 5 / 8 | 11 / 1024 | 0 / 8 |
| Decoder on identical codes | 3 / 8 | 4 / 1024 | 0 / 8 |
| Restored decoder | 0 / 8 | 0 / 1024 | 0 / 8 |
| Keep scale 0 | 8 / 8 | 943 / 1024 | 8 / 8 |
| Keep through scale 6 | 8 / 8 | 429 / 1024 | 8 / 8 |
| Keep through scale 10 | 8 / 8 | 87 / 1024 | 0 / 8 |

Changing the first learned projection changed sampled code indices at that level and subsequent levels. That cascade can account for large output drift even while the initial draw remains fixed. Narrative quality and causal support for global planning remain unmeasured.

## Sudoku Easy solving

Both generator edits changed some codes, with 14 code differences on one board after the first-head edit and two code differences across two boards after the final-head edit. All 712 raw decoder IDs and all eight rendered boards stayed exact under each head edit and the fixed-code decoder edit. Omitting only the last residual scale changed 95 raw IDs across all eight boards. This particular specialist tolerated the three single-weight perturbations at the output level while remaining sensitive to dropping finer residual contributions.

| Arm | Changed boards | Raw IDs changed | Valid solves with givens | Published exact |
| --- | ---: | ---: | ---: | ---: |
| Native | — | — | 8 / 8 | 8 / 8 |
| First head | 0 / 8 | 0 / 712 | 8 / 8 | 8 / 8 |
| Last head | 0 / 8 | 0 / 712 | 8 / 8 | 8 / 8 |
| Decoder on identical codes | 0 / 8 | 0 / 712 | 8 / 8 | 8 / 8 |
| Restored decoder | 0 / 8 | 0 / 712 | 8 / 8 | 8 / 8 |
| Keep scale 0 | 8 / 8 | 563 / 712 | 0 / 8 | 0 / 8 |
| Keep through scale 6 | 8 / 8 | 427 / 712 | 0 / 8 | 0 / 8 |
| Keep through scale 10 | 8 / 8 | 95 / 712 | 0 / 8 | 0 / 8 |

Each scale cutoff had eight paired losses and crossed the frozen two-solve threshold. Each rendered seven boards of the required shape, and no boards preserved all givens or satisfied every Sudoku constraint. This identifies a capability dependency on the last residual contribution under this design intervention. The tested 25% single-tensor edits all had zero losses.

## Intervention identities and cost

All tensor names below are keys within the checkpoint's `model` dictionary. The [weight manifest](weights.json) records the full key as `model/<name>`, per-tensor hashes and exact measured deltas. Every edited tensor restored to its original SHA-256. The four-thread worker times include digest verification, initialization and all eight arms.

| Bundle | Generator tensors in `generator.pt` | Decoder tensor in `tokenizer.pt` | Wall time | Cgroup peak |
| --- | --- | --- | ---: | ---: |
| XSum | `lm_heads.0.proj.weight`, `lm_heads.8.proj.weight`, 294,912 FP32 elements each | `decoder.middle_block.mlp.c_proj.weight`, 589,824 elements | 115.45 s | 1.63 GB |
| TinyStories | `lm_heads.0.proj.weight`, `lm_heads.10.proj.weight`, 294,912 FP32 elements each | `decoder.middle_block.mlp.c_proj.weight`, 589,824 elements | 26.45 s | 1.55 GB |
| Sudoku Easy | `lm_heads.0.weight`, `lm_heads.11.weight`, 8,192 FP32 elements each | `decoder.middle_block.mlp.c_proj.weight`, 262,144 elements | 12.08 s | 0.54 GB |

Equal weight-norm fractions can induce unequal activation shifts. These effects describe the selected direction, magnitude, checkpoint, sampler and panel. The fresh IDs and payloads were checked against the previous survey's fixtures. Public test data and references can have appeared in training.

## Evidence and replay

The local archive is `/data/violet/public-models/capability-atlas-01/ncm`. Per-arm typed predictions, original raw decoder IDs, full sampled codes and SHA-256 manifests are in the three `*-02/` run directories. Each run's `report.json` records all per-case changes, exact before/perturbed/restored tensor digests, achieved norms and arm timings. The separate `grade-01/` directory retains the original XSum ROUGE output and Sudoku constraint scores. Its XSum ROUGE artifact reproduced the standalone grader output byte for byte. The [paired table](per-case.tsv) tracks all 192 model–arm–case combinations. A dash marks an inapplicable field. Source-only inputs and public references were separated in `panels/`. The immutable protocol commit is `3945dbf62bb3aa125ba63ad812e7ef8e931fce8c` and the inference receipt source is `073e799764b8a9da410ca9d9a6c8ef92ef17532d`. The three model `*-01` attempts failed in the sandbox launcher before any inference and are retained. A host path fix left the frozen methodology unchanged.

Replay from the Violet root using the existing CPU runner, pinned bundles and grading dependencies. Assign `archive` to a fresh archive directory and create it before running the commands.

```sh
lock=/data/violet/public-models/module-survey-01/cpu.lock
grader=/data/violet/public-models/module-survey-01/grader-private

flock "$lock" workflow/run-cpu --receipt "$archive/panels.worker.json" -- \
  "$grader/venv/bin/python" -B experiments/capability-atlas/ncm/panels.py "$grader" "$archive/panels"

for model in xsum tinystories sudoku; do
  flock "$lock" workflow/run-cpu --receipt "$archive/$model-02.worker.json" -- \
    python3 -B experiments/capability-atlas/ncm/atlas.py \
    "$model" "$archive/panels/cases/$model.jsonl" "$archive/$model-02"
done

flock "$lock" workflow/run-cpu --receipt "$archive/grade.worker.json" -- \
  "$grader/venv/bin/python" -B experiments/capability-atlas/ncm/grade.py "$archive" "$archive/grade"
```
