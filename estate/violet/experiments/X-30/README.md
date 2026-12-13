# X-30 · Watching, revising, and acting

The [architecture decisions](disposition.md) record the verified correction, PushT, and media outcomes. The [episode lane](media/README.md) accepts complete local sources. The [full-film evidence](disposition.md#full-creator-films) identifies the creator films and the remaining matched comparison.

The [named-object experiment](media/object-motion/named/result.md) tests whether released object names can replace annotated starting boxes. Its staged checks separate identifying the object, tracking it, and reading when it moved.
The [motion-rule comparison](media/object-motion/readout/result.md) isolates when-motion decisions on the same sealed trajectories.
The [referring-expression test](media/object-motion/referring/result.md) separates finding plausible boxes from choosing the object described by the user.
The [fixed-box ranking comparison](media/object-motion/ranking/result.md) compares a second model against reusing the original detector's description proposals.

X-30 measures three separate outcomes. The episode lane follows how observations turn into timestamped claims and what survives into later answers. The PushT lane checks whether a rendered view changes which action achieves an independent spatial goal. The correction lane tests whether a verified revision changes a later answer or action and survives replay.

The Rust module coordinator owns the meaning of observations, proposals, checks, and corrections. Each model adapter exports its own view of the relevant state. The host carries out media decoding, inference, journaling and reporting. A picture or predicted future retains its source and hypothesis identity. An independent result can verify an action or a claim after the candidate output is frozen. [Composite interface](../intelligence-modules/composite-architecture.md) · [X-29 design evidence](../X-29/research-pivots.md)

The `violet-project` JSONL entry point rebuilds the evidence prefix at `as_known_ms`. A query's `at_ms` selects the effective time within that prefix. The two times let a caller reconstruct a belief about an earlier event without making a later review available to an earlier decision. The input task selects visual geometry, graph ranking, causal mechanisms, text, or code. A ready reply includes the query binding, accepted proposal, review, and source spans. Incomplete and over-budget replies are explicit. The visual projection renders bounded checked geometry to SVG. The inference host handles raster, frame, and checkpoint-specific preprocessing. [Projection entry point](../intelligence-modules/core/src/bin/violet-project.rs)

## Episode sources

| Source | Evidence to trace |
| --- | --- |
| [Veritasium · The Most Misunderstood Concept in Physics](https://www.youtube.com/watch?v=DxL2HoqLbyA) | Which physical demonstrations support explanations of entropy |
| [Kurzgesagt · How to Build a Dyson Sphere](https://www.youtube.com/watch?v=pP44EPBMb8A) | Which dependencies are observed, assumed, or speculative |
| [3Blue1Brown · Linear Transformations and Matrices](https://www.3blue1brown.com/lessons/linear-transformations/) | How basis-vector motion supports predictions for a different vector |

The source intake expects authorized local video and audio. Episode coverage is defined over consecutive 30-second windows, including the final partial window. Retain candidate state after each window and keep earlier snapshots available when corrections arrive. The scored episode panel uses 12 evidence questions and four transfer pairs per source. Match the available observations and inference budget for the flat, typed, and typed-rendered conditions. The no-episode and transcript-only controls measure other information boundaries. Report original-source, synthetic, and task-native scores separately.

## Bounded attempts and recoverable scratch

From a Violet checkout, launch a unique attempt through the shared four-core worker. The archive root is `/data/violet/x30-runs`; the host must mount `/data`. Commands write intermediate files to `VIOLET_X30_SCRATCH` and keep reproducibility artifacts in `VIOLET_X30_ARTIFACTS` or the corresponding private lane archive. Open temporary or model caches outside the attempt tree explicitly when they are intended for reuse.

```sh
python3 -B experiments/X-30/lifecycle.py /data/violet/x30-runs ATTEMPT_ID 1200 -- COMMAND ARG
```

The launcher accounts for up to 12 cumulative worker-hours. A terminal manifest binds the worker receipt, command streams, and evidence files. The launcher verifies those files before moving the manifest-owned scratch directory to recoverable trash on the same volume. Every launch also reconciles closed earlier attempts. Scratch for ambiguous attempts remains in place. Trash occupies space until it is emptied. Source media, models, and sealed evidence are outside the eligible scratch tree.
