# X-52 · Future-only social state prediction

## Question and status

Does a small future-only latent predictor trained on human conversations improve prediction of observable state changes over supervised and persistence controls when workflow and action history are fixed and a user instruction changes the correct outcome?

This is a calibration-first study, not evidence that a model has social understanding. The first paid phase is an actual Train-only Colab calibration smoke capped at **10 CU**. The total campaign ceiling, including all later training, is **200 CU**. No phase may exceed the remaining campaign budget. Do not spend the next allocation until the preceding phase has a written decision and the protocol's stop conditions are met.

## Source and model boundary

- Use the official ABCD **Train split only** on Colab. The release revision is `6b8700ce67c6b37b062dd7a60abc76d7ef832a97` and contains 8,034 Train dialogues. The upload receipt binds the selected rows to the source archive and exporter.
- The architecture donor is Social-JEPA: a frozen RoBERTa-base-class encoder (about 125M parameters) with a small approximately 64-dimensional predictor. Treat these as design targets until the exact model/configuration is pinned; do not claim a particular donor checkpoint or reproduce donor results without verified provenance.
- Predict representations of the logged future windows. At `h=1`, the target encodes the selected action's recorded response. The longer head encodes the three complete following human turns where available. Mask an incomplete longer target. The context ends immediately before the selected action and includes previously observed action responses. Keep the selected action in its own input. Gold annotations and future observations stay outside the model's context and features.
- SGD auxiliary data has distinct provenance from ABCD. It is **deferred**: it may be considered only in a separately registered later phase, with its source revision, split, licenses/custody, overlap audit, and contribution reported separately. Never silently merge it into ABCD Train or use it to tune the first smoke.
- X-51's four shared interpretation failures, from two arms that each passed 12 of 16 held episodes, define a diagnostic slice. Keep these cases outside fitting and confirmatory scoring.

## Phased execution

### Phase 0 — local specification and custody (0 CU)

Before upload, freeze the model/config, Train-only data manifest and hashes, feature contract, split audit, metric definitions, stopping rules, and planned resource limits. Verify that the source's official test material remains local. Build the upload from allowlisted Train records only and inspect its contents before transfer. If any split membership, donor version, or required target cannot be established, stop before spending CU.

Prepare a prospective local evaluation set from human material with paired examples. Within each pair, keep action, workflow, and preceding history fixed while changing a meaning-bearing semantic element. Semantic flips must be discovered in the source material or independently audited by humans against it; do not manufacture labels by templating or assumed counterfactuals. Preserve source provenance and adjudication. Keep this evaluation material, official test material, and keys off Colab and out of fitting, checkpoint selection, and threshold tuning.

### Phase 1 — Train-only calibration smoke (≤10 CU)

Run the smallest real training job needed to establish that the pinned Train-only pipeline loads, optimizes the declared heads, produces finite losses/gradients, and yields reproducible checkpoints and resource receipts. This is an operational calibration smoke, not a benchmark and not a performance claim. Do not evaluate official test or prospective holdout, tune on them, or report a generalization result from this phase. Stop at 10 CU even if calibration is incomplete; document the failure and seek a new explicit phase plan within the 200 CU ceiling.

The smoke uses 32 source-ordered Train dialogues and 117 action rows. The frozen public RoBERTa-base encoder uses 256 input tokens per window at most and attention-masked mean pooling. The predictor uses a fixed signed projection to 64 dimensions, train-only target normalization, and direct heads for the two horizons. Both two-epoch fits observe the same logged action history. The text arm also receives the encoded prefix. The donor workflow label is retained for audit. This phase tests direct logged-action forecasting. Multi-step planning requires an executable environment or verified interventions.

### Later phases — conditional

Only after reviewing the smoke receipt may a later phase train a full candidate or introduce the separately sourced SGD auxiliary data. Any added data, objective, architecture, or budget changes require a protocol revision before execution. Retain the official test locally for a later independent evaluation; its availability does not authorize training or model selection on it. Keep cumulative Colab usage at or below 200 CU.

## Controls and evaluation

Freeze each candidate before opening the prospective local holdout. Compare identical examples and scoring rules across:

1. a strong supervised next-state baseline using the same allowed inputs;
2. action-only and workflow-only predictors;
3. history-only predictor;
4. persistence (copy the latest observed state/action);
5. a competent autoregressive sequence baseline;
6. the future-only latent predictor at `h=1` and `h=3`.

Report paired results on both members of each human-grounded semantic-flip pair, including whether the prediction changes in the expected direction while action, workflow, and history remain fixed. Include per-pair outcomes and aggregate paired metrics with uncertainty intervals appropriate to the number of independent source conversations. Do not count turns from one conversation as independent samples. Report missing, malformed, and unscorable outputs in denominators, with counts.

Report at minimum: exact next-state/action accuracy where labels support it; per-class precision/recall and macro-F1; paired flip consistency and direction accuracy; performance by horizon (`h=1`, `h=3`); calibration (Brier score and reliability bins when probabilities exist); and inference latency and peak memory. Clearly distinguish observed metrics from unavailable metrics. No success threshold is implied by this protocol; thresholds and statistical decision rules must be fixed before holdout access.

Counterfactual claims are allowed only when the donor environment is executable and the intervention is specified, or when a real intervention exists in source material. Otherwise report paired observational semantic-flip results, not counterfactual causal effects.

## Resource and integrity limits

- Fit and fine-tune on Colab. Local work covers builds, custody checks and inference qualification. Held scoring requires a frozen candidate.
- On G15, cap the experiment process at **4096 MiB** and target **≤3072 MiB peak**. Record measured peak and workload. If the target is exceeded, report it; do not silently shrink the model or change precision after seeing evaluation outcomes.
- Keep official test data and keys local. No test-derived gradients, checkpoint selection, prompt changes, threshold tuning, or repeated retries. Record every attempted candidate and failed run.
- Receipts must bind source and split identity, data hashes, code/config/checkpoint hashes, seed, CU consumed, hardware/runtime, and any deviations. Do not claim an artifact, executable donor environment, intervention, or test suite exists until inspected and pinned.

## Stop and interpretation

Stop if Train-only custody cannot be proved, future leakage is found, the semantic-flip pairs cannot be independently grounded, resources exceed the hard cap, or cumulative usage would exceed 200 CU. A smoke pass establishes pipeline calibration only. A lower latent loss or success on X-51 shared errors alone does not establish transfer or causal understanding. Confirmatory conclusions require the frozen prospective paired evaluation, all controls, conversation-level uncertainty, and disclosed contamination/limitations.
