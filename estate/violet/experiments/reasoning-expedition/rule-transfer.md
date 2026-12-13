# H1 — Rule transfer across representations

Preregistered study design. The [decision charter](decision-charter.md) defines the shared budgets and acceptance rules. The [source inventory](source-pins.md) identifies the public inputs.

## Claim and estimand

Test whether the candidate can infer a reusable rule from examples and apply it when surface form, object names, or combinations change. Estimate each required contrast within a dataset and source-native split; do not pool raw item counts across ConceptARC, COGS, and CLEVR-CoGenT. The primary unit is the task/item’s native correct output, with family-level results retained so a large split cannot hide a small family failure.

Required crossed conditions, independently within each dataset:

| Evidence / representation | Symbolic inference off | Symbolic inference on |
|---|---|---|
| Flat | Original task evidence serialized in the benchmark’s customary flat form; answer directly. | Same evidence; candidate emits a typed rule/program, then a frozen deterministic executor returns the answer. |
| Structured | Same facts in a lossless, explicitly typed schema; answer directly. | Same structured facts; same typed rule/program contract and executor. |

Keep the model, prompt budget, demonstrations, target, and permitted evidence fixed across the four arms. Structure may reorder or type fields but may not add facts. Freeze the rule representation, operator vocabulary, interpreter, search limits, and identical evidence made available to the disabled arm before inference. Executors are not answer oracles: they execute only candidate-produced rules. Invalid or non-executable outputs score incorrect. Report executor coverage and invalid-output rates separately. For CoGenT, ground-truth scene graphs are a separate **oracle-input sensitivity stratum**, never silently mixed with raw-image results; all four crossed arms are compared within a given image/evidence stratum.

## Source prerequisites and public/hidden inputs

| Source | Public source facts and permitted materials | Access or leakage boundary |
|---|---|---|
| ConceptARC | [Maintainer corpus and README](https://github.com/victorvikram/ConceptARC): 16 concept groups × 10 tasks; each task has 1–4 demonstrations and 3 test inputs, encoded as ARC JSON grids. MinimalTasks are attention checks and are excluded from published model results. | Corpus, demonstrations and target grids are public. Keep each target output hidden from the evaluated call. The released human/machine results workbook is not input or tuning data. |
| COGS | [Original paper](https://aclanthology.org/2020.emnlp-main.731/) and [author repository](https://github.com/najoungkim/COGS): rule-generated English-to-lambda-calculus semantic parsing; the official generalization split contains systematic gaps from training and 21 construction categories. | Use the exact official split files and freeze their revision/hash. Never expose target logical forms or test labels. COGS is not inherently visually grounded; grounding extensions below are separately generated and labeled as such. |
| CLEVR-CoGenT | [Original CLEVR project/data page](https://cs.stanford.edu/people/jcjohns/clevr/): condition A/B images, questions, answers, scene annotations and functional programs; CoGenT has A train, A/B validation, and B test partitions. A uses gray/blue/brown/yellow cubes and red/green/purple/cyan cylinders; B swaps those allowed color sets; spheres can be any color. | Use released questions and image bytes. The pinned official no-images archive contains labeled validation A/B, but test A/B question files have no answer/program fields and test scenes are absent. Never supply gold functional programs. Scene graphs are privileged annotations; tag them `oracle_scene` and report separately from `raw_image`. |

The CLEVR project page has a duplicated test-B row/count ambiguity. The pinned v1.0 no-images archive inspection resolves distinct `CLEVR_testA_questions.json` and `CLEVR_testB_questions.json` files; test questions lack answer/program fields and test scene files are absent, while validation A/B labels are available. Therefore the primary held-out composition evaluation uses labeled valB, and test-B remains unavailable absent an authorized external grader. Do not infer labels from third-party repackaging. Preflight all request sizes and image-capable model access before opening selected labels.

## Frozen sample frame and controls

- **ConceptARC:** one response per selected task returns all three test-grid predictions. Select at most two tasks in each of the 16 concept groups (≤32 task decisions), with all three test input grids shown and all three target output grids withheld. The independent custodian applies the charter’s secret keyed order before outcome access. Demonstrations are task-local. Primary root score is exact completion of all three query grids per task. Report per-grid accuracy and all 16 concept clusters as descriptive breakdowns.
- **COGS:** select four sentences in each of the 21 official generalization categories (84 sentence decisions), under the same sealed selection process and official `gen.tsv` split. Freeze repo commit/split hashes; source reports 21,000 lines across 21 categories. Never expose target logical forms. Primary score is exact released logical-form match per sentence using only the frozen canonical normalization; report predicate/argument-role errors. Cluster by category, not sentence count.
- **CLEVR-CoGenT:** select 32 Condition-A and 64 Condition-B labeled validation scenes, one official source question per scene, emphasizing B’s systematicity-affected combinations. Freeze scene/image IDs before outcomes. Keep A and B validation splits distinct; test-B remains pending unless officially labeled. Primary score is correct answer per scene/question; do not score a generated functional program as task success merely because an oracle program is available to the evaluator. Raw-pixel evaluation is primary only if every compared model accepts the identical image. A common lossless object-list projection is a distinct reasoning-only analysis, never pooled with the pixel modality. If gold scene annotations are used as a sensitivity stratum, label `oracle_scene` and report separately.
- **Primary comparators:** compare the enabled rule engine with the same candidate’s operator-disabled cell over identical selected evidence, and with the frozen competent general-purpose control and matched hosted Codex Luna Low. Freeze the control’s implementation/version before outcomes; do not select the best-looking control after seeing held-out labels. The charter defines the required adoption contrast and threshold.
- **Controls:** (1) direct flat baseline; (2) lossless structured serialization without solver; (3) candidate program plus executor; (4) label-preserving identity/no-op items; (5) deliberate contrast pairs with one changed attribute, relation, or argument role; (6) candidate-independent deterministic scorer over frozen outputs. No development examples overlap by source ID, image ID, task ID, or generated seed.

## Counterbalanced extensions

These are new-condition probes, not official benchmark scores. Build them from public task generators or by a blinded author, publish generator/version/seed and keep answer keys sealed until outputs are frozen.

1. **Rename:** bijectively replace entity aliases/colors/nouns with fresh names while preserving all relations and targets. Include a consistent alias legend in one condition and remove it in a counterfactual control. For CLEVR, preserve canonical attributes and alter only question-level names through a checked bijection; never alter pixels while keeping stale annotations.
2. **Reverse/order:** reorder grid rows/columns with an inverse coordinate map, reorder structured fields, or reverse COGS argument surface order using valid active/passive alternations. The expected answer transforms under the known inverse mapping; include untouched controls to catch accidental global inversion.
3. **Role grounding:** use COGS subject/object and recipient/theme alternations; for CLEVR use minimal question pairs that swap the relational argument/target while keeping the scene fixed. Verify that role swap changes the answer where gold structure says it should and preserves it on a matched symmetric case. ConceptARC roles are inferred from input-output demonstrations, not added as oracle labels.
4. **Fresh family compositions:** generate held-out combinations of known primitives and newly named entities under a frozen grammar, without changing the task’s solution rule. Preserve original tests as official-source results and score generated extensions separately.

## Metrics, failure paths, limits

Orient native metrics to `[0,1]`: all-three-grid exact task completion (ConceptARC); exact released logical form per sentence (COGS); correct answer per scene/question (CLEVR). Per-grid accuracy, role errors, malformed outputs and executor validity are diagnostics. Compare each candidate engine with the frozen competent general-purpose control and matched hosted Codex Luna Low, as specified in the charter. Inferential clusters are ConceptARC concept groups (16) and COGS construction categories (21). For CLEVR, a scene/image is the proposed root unit and A/B are strata, not clusters; verify selected scenes are distinct generated roots and account for shared question templates before treating them as independent. If independence cannot be established from the pinned release, report descriptive effects and mark that inferential gate unavailable. Semantics-preserving recodings use translated answer keys; include no-op and minimal rule-changing pairs as required gates. No pooled score can mask a failed modality or required family.

Treat parser failure, malformed program, invalid grid, timeout, or empty answer as incorrect and count it in the denominator. If a provider cannot accept the exact required image input before admission, its pixel-modality contrast is unavailable; do not switch to object-list and call it image-comparable. Once admitted with matching pixels, unsupported image handling or invalid outputs count incorrect. Keep abstentions distinct from parser failure. If a required source artifact, split, or legal raw input cannot be obtained, mark that contrast pending; do not substitute a synthetic “equivalent.” If only `oracle_scene` succeeds, report privileged structured-grounding dependence rather than claim raw visual rule transfer. Public ConceptARC is not pristine unseen-source evidence: published evaluations such as [BDH-CQ](https://arxiv.org/abs/2608.09888) have already reported ConceptARC results, and prior exposure of the evaluated model is unknown. Fresh sealed extensions can support only the defined new-condition claim. Finite hand-built tasks provide bounded evidence; high success on these public sources does not establish open-world compositional reasoning.

## Model and input identity

When a matched hosted run is available, the named model condition is **Codex Luna Low**, exact hosted configuration frozen in the charter/run manifest. Send only the original public task’s allowed inputs, no answer keys, no hidden test labels, no private memory, and no information from another arm. Record model/config identifier, prompt bytes, tool/executor version, per-call usage, timestamps, source revisions and hashes. If the named condition is inaccessible or not capability-matched, leave the gate pending; do not silently substitute a different model.

## Primary sources

- [ConceptARC repository and corpus description](https://github.com/victorvikram/ConceptARC)
- [ConceptARC paper](https://arxiv.org/abs/2305.07141)
- [COGS paper (ACL Anthology)](https://aclanthology.org/2020.emnlp-main.731/)
- [COGS author repository](https://github.com/najoungkim/COGS)
- [CLEVR / CLEVR-CoGenT project page and downloads](https://cs.stanford.edu/people/jcjohns/clevr/)
- [CLEVR paper (CVPR Open Access)](https://openaccess.thecvf.com/content_cvpr_2017/papers/Johnson_CLEVR_A_Diagnostic_CVPR_2017_paper.pdf)
