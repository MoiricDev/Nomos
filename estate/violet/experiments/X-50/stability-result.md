# X-50 frozen V5 experiment

The V5 brain failed its registered Train stability qualification. On the original batch, seed 50 and perturbation amplitude 0.001, the independent trace reproduced the depth-2 gain of **4.064377161877094×**. The instrumented and production workspace and thought matched exactly at all 32 depths. The 4.0× eligibility threshold remains in force. X-50 uses its own confirmation cohort and requires no X-48 result.

## Recurrence across 32 steps

We crossed three perturbation seeds with three amplitudes on the six original Train-probe representatives. All 54 starting perturbations were measurable. The unperturbed workspace and thought remained bit-for-bit identical to the production step throughout every run. Four families crossed 4.0× at some point. Only the Rust lock-repair probe stayed above it at depth 32, in all nine settings.

| Train probe | Peak depth across settings | Peak gain | Gain at depth 32 |
| --- | ---: | ---: | ---: |
| Formal operator | 7 | 3.836–3.842× | 3.077–3.090× |
| Rust lock repair | 9 | 4.513–4.537× | 4.040–4.084× |
| Typed recall | 9–10 | 3.845–3.852× | 3.491–3.521× |
| Prose constraint | 8 | 4.300–4.309× | 3.822–3.845× |
| Correction | 9 | 4.152–4.161× | 3.362–3.379× |
| Clarification | 11–12 | 4.234–4.245× | 3.783–3.797× |

At depth one, RMS normalization multiplied the measured separation by 3.246–3.786×. At depth two, replaying the perturbed workspace with the unperturbed previous thought changed the separation by at most 0.00465% across the grid. The direct paired replay supports a small contribution from that feedback at this step. It does not measure feedback’s role later in the rollout. The centered participation ratio of the six pooled baseline thoughts ranged from 3.737 to 4.324. These measurements cover one representative per family and 32 steps.

## What the Train checks establish

The audited shard contains 768 optimizer episodes and 96 probe episodes. No episode ID or near-miss family crossed the split. The frozen schedule selected one probe episode in each of the six families. On one optimizer turn unrolled to depth four, all six monitored online parameter tensors received finite nonzero gradients. The EMA teacher remained detached. Replacing the verified outcome preserved both proposal scores and current loss. Changing the successor observation preserved scores and shifted loss from 0.348791 to 0.345336. The separately calculated hinge matched the 0.250705 loss increment over reconstruction, with identical predictor gradients.

On held Train cases from one formal family, the depth-32 proposer ranked the authorized choice first in both menu orders on **5/16**, comprising **5/8 SAT and 0/8 UNSAT**. This measures candidate ranking before final verification. The gradient checks used fixed weights and no optimizer update.

## Decisions at fixed depth

The managed Blade CUDA run completed **576/576** fresh-state trajectories and all **1,440** assigned turns. Every final plan and reply was present and scorable. At each of depths 1, 2, 8, and 32, **72/144** pre-render decisions and rendered decisions were correct. At each depth, **24/48** original/paraphrase pairs, **24/48** original/changed pairs, and **24/48** complete triples were correct for both plan and reply.

| Train family | Correct variants at each depth | Correct triples at each depth | Observed serving behavior |
| --- | ---: | ---: | --- |
| Typed recall | 24/24 | 8/8 | Returned the registered value |
| Correction | 24/24 | 8/8 | Returned the corrected value |
| Clarification | 24/24 | 8/8 | Distinguished missing and present lookup state |
| Prose constraint with distractor | 0/24 | 0/8 | Escalated 90 queries and requested clarification on six at depth 8. All 96 called for a direct answer |
| Formal operator | 0/24 | 0/8 | Failed to produce a proposal |
| Rust lock order | 0/24 | 0/8 | Failed to produce a proposal |

Agreement by itself overstated success. Raw original/paraphrase agreement was 48, 47, 47, and 48 of 48 across increasing depths. Repeated wrong answers counted as agreement. No formal or Rust trajectory produced an eligible proposal, and there were zero verifier calls across the full cohort. In the separate known-answer CUDA smoke, all 24 final decisions passed.

Increasing the depth did not change which decisions passed. The gain crossing and the semantic outcomes vary by family. Correction and clarification passed even when their corresponding numerical probes crossed 4.0× before settling. Formal failed at all depths although its probe stayed below 4.0×. The two diagnostics use different inputs, so these family-level comparisons cannot establish a causal link between numerical gain and individual decisions. The observed failure sites support investigating proposal generation and prose routing before attributing these errors to recurrent state.

## How to read the semantic measurement

The frozen set has eight original/paraphrase/changed triples in each of six Train-only families. Each variant starts with fresh state. Pair scores require both variants to match their own expected decisions. Missing outputs count as failures. The ordinary serving path performs proposal generation and rendering. Independently constructed Metron requests provide 24 formal and 24 Rust witnesses. Those witnesses establish the expected answers. The formal and Rust prompts use natural language outside the current proposal grammar, so a routing failure leaves ranking and verification untested on that trajectory.

Typed recall and correction primarily vary the introductory turn and end with a literal lookup. Clarification tests whether that lookup escalates when its value is absent and returns directly when present. Its changed-variant check scores the route. Prose grading uses the exact short value and can reject a meaning-preserving sentence. A verified rendered decision uses the verifier receipt and the serving path's fidelity check. The eight Rust narratives exercise three distinct lock-order configurations.

The candidate, key, and witness digests were frozen before inspecting numerical outcomes. The first freeze receipt accidentally appended the Metron binary digest to the generator revision. A linked provenance correction records both identifiers separately and preserves all three artifact digests and the original receipt.

## Frozen Blade controls

All eight inference arms completed under the shared 1,843 ms turn deadline. The Dev unit is a whole episode, SansIO is one coding task, and a diagnostic unit is one turn. Deadlines and missing replies count as failures.

| Inference arm | Dev episodes | SansIO tasks | Diagnostic turns |
| --- | ---: | ---: | ---: |
| Legacy V5 (C0a) | 1/32 | 0/48 | 0/22 |
| No-JEPA model with the same tools (C0b) | 6/32 | 0/48 | 0/22 |
| Matched depth-1 search | 0/32 | 0/48 | 0/22 |
| Depth 32 | 0/32 | 0/48 | 1/22 |
| Zero state | 0/32 | 0/48 | 1/22 |
| Wrong episode, workspace only, or Titans only (each arm) | 0/32 | — | — |

Depth 32 trailed C0b by 18.75 percentage points on Dev (descriptive paired 95% bootstrap interval −34.375 to −6.25 points) and C0a by 3.125 points (−9.375 to 0). The bootstrap used 10,000 paired resamples, seed 50. Every SansIO comparison observed zero wins and zero losses. Of C0b’s 32 available coding replies, 13 passed the registered executable tests. All 13 wrapped the requested method in an implementation block or code fence, which failed the frozen output contract. Sixteen tasks received no output.

Zeroing state reproduced the depth-32 replies and error statuses on all 174 turns. Replacing each registered state component also reproduced the 104 Dev replies. This provides no observed output advantage for correct state on these controls. Many tasks failed under every intervention, limiting what the equality says about internal state use.

## Resources and funding

The full semantic run peaked at **1,756.98 MiB** of measured device memory, used zero swap and released all device memory on exit. The managed local inference configuration required 4,800 MiB free on Blade, with a 3,072 MiB application device-memory cap. The separate Colab CUDA trainer built successfully in a rootless Ubuntu 24.04 environment and passed the ELF ABI check (GLIBC 2.39, GLIBCXX 3.4.32). No optimization steps or remote allocation occurred. Training remains subject to the registered stability qualification and the 200 CU ceiling.

## Registration and evidence

The registered hypotheses, perturbations, depths and decision rules are in the [experiment registration](stability-experiment.md). The funding conditions and budget tranches are in the [launch protocol](launch-protocol.md).

The [JEPA conversation direction](jepa-conversation-direction.md) describes the proposed follow-up on dialogue-state prediction and action selection.

| Evidence on the research host | Location under `/data/violet/x50-runs/` |
| --- | --- |
| Train checks and held proposer ranking | `verification/train-invariants.gLdRjEoe/report.json` |
| Recurrence binary, pinned inputs, per-family 32-step measurements and timings | `verification/recurrence-trace-v1/` |
| Sealed Train-only semantic case digests and corrected source binding | `semantic-v1/freeze-provenance-corrected-v1.json` |
| Local inference control receipts and independent grading evidence | `controls/independent-grades-v1/` |
| Frozen control comparisons and scoring gate | `verification/frozen-phase0-score/current/` |
| Offline Colab trainer build log and binary digest | `verification/colab-trainer-build.L4Gt8u/` |
| Frozen semantic predictions, scores, and worker resource receipt | `semantic-diagnostic/train48-cuda/` |
