# Three-bit discrete-flow analytical control: frozen protocol

## Question and scope

The existing flow screen exactly enumerates a two-bit mask process. Does its
finite-step endpoint bias under correlated oracle conditionals persist when the
target has genuinely three-way structure? This is an analytical qualification
of the reveal schedule and state accounting. It does not measure learned
denoising, repair quality, model capability, or device speed.

## Frozen inputs and arms

Use three strictly positive target laws over `000` through `111`, in that
lexicographic order:

* `independent`: `[0.125, 0.125, 0.125, 0.125, 0.125, 0.125, 0.125, 0.125]`.
* `parity_tilt`: `[0.20, 0.05, 0.05, 0.20, 0.05, 0.20, 0.20, 0.05]`.
* `three_way_tilt`: `[0.20, 0.10, 0.10, 0.10, 0.10, 0.10, 0.10, 0.20]`.

For each law, enumerate 1, 2, 4, 8 and 16 flow steps. The treatment is the
independent-coordinate Euler reveal with exact target conditional marginals,
revealing a still-masked coordinate with hazard `1 / (steps - step_index)`.
Updates at one step use only the pre-step visible coordinates, so simultaneous
reveals are conditionally independent. Positive control is the exact target
law (equivalent to a two-draw/three-draw AR sampler with true conditionals).
Negative control is the product of target marginals. All outcomes use exact
rational arithmetic; no random draws or model weights are involved.

## Frozen derivation and checks

State is one of `0`, `1`, or mask for each coordinate (27 total states). At each
step, enumerate every subset of masked coordinates that reveals, and every
binary assignment to that subset; multiply the reveal probabilities and the
conditional coordinate probabilities given the old visible assignment. Sum
mass by resulting state. Separately enumerate a coordinate-kernel tensor
update over all 27 old states. The two independently written calculations must
agree exactly, total mass must equal one at every step, and no masks may remain
at the final step. Compute total-variation distance to both the target law and
the product-marginal control.

**Decision rule frozen before run:** If both implementations agree and the
three-way correlated targets retain nonzero finite-step target error while the
independent law remains exact, conclude only that tie-induced endpoint bias is
not a two-bit artifact. If correlated error falls with added steps, preserve
that as a schedule/fidelity tradeoff, not a quality or speed win. Any mismatch,
mass loss, residual final mask, or nonzero independent-law error is a failed
qualification and blocks using this derivation as evidence. Either outcome
leaves X-05 waiting for a learned-denoiser, typed-repair comparison.

## Provenance and resources

Reference: [Discrete Flow Matching, equations 12 and 24](https://arxiv.org/abs/2407.15595).
Prior local two-bit result and scope: [X-26 flow report](../../intelligence-modules/other/README.md#discrete-flow-matching).
The candidate, exact-law reference, targets, schedules and expected checks are
this versioned source file and `dfm_three_bit.py`. No external data, hidden
scorer, or pretrained weights are mounted. Raw output and worker receipt are
stored under `/data/violet/public-models/capability-atlas-01/concepts/`.
