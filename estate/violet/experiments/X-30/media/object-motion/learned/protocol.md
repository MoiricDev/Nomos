# Can a learned object tracker support exact video evidence?

On the first Perception Test panel, the sequential template tracker retained
target identity at the annotated evidence checkpoints in both orientations
for 2 of 18 sources. Even an oracle supplying the correct direction and
interval could only admit those two. This trial changes the tracking
mechanism and keeps the evidence contract fixed.

## Panel and comparison

Use the [published selection and grading rules](../protocol.md) on a fresh
balanced cohort from the same release. Exclude every X-31 source and every
source from the preceding object-motion study. Order eligible windows by
the same hash rule with the domain `violet-x30-learned-object-motion-v1`.
Enroll 18 sources, six per class, with the published balanced fallback.
This remains a development panel and release overlap with checkpoint
training has not been established.

Run the frozen static, independent anchor, and sequential template
comparisons on these same inputs. Use the published Apache-2.0
[SAM 2.1 Hiera Tiny release](https://huggingface.co/facebook/sam2.1-hiera-tiny)
at `de431c4043854a71d8101e17995dfe596bf101a5` as the fourth arm.
The model gets one annotated box on the first frame of each orientation.
Use its released image size, the native temporal memory, and all 31
projected frames in their presented order. Extract each subsequent
checkpoint's tight box from positive mask logits mapped back to the
source canvas. A missing mask or a mask filling the canvas gives an
unknown box. Apply the existing decision, citation and state admission
rules to all four arms. Keep the label key and the other orientation's
seed outside each inference process.

## Decisions

Qualify the installed model and execution path on synthetic input first.
Use one current-boot qualified 3,584 MiB GPU worker with four physical CPU
cores and a 600-second inference cap. Freeze checkpoint and source
identities before any scored observations. No fitted thresholds or
checkpoint edits are part of this comparison.

Advance the learned tracker to a transfer evaluation if both orientations
are grounded for at least two thirds of sources, at least half of each
class, and a net gain of at least three over the independent anchor.
Report the learned and sequential comparison on the same cases, the
exact-answer and oracle-citation breakdown, post-seed box overlap,
runtime, and peak resources. Classify runtime failure separately from
an evaluated method that misses the grounding gate. Score the frozen
traces independently and check the exact world-state admission decisions.
