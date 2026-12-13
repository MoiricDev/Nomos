# Can Violet cite the motion of one marked object?

The previous video-language run was sensitive to frame order and
produced zero grounded answers. This development experiment tests a
narrower interface: an observer gets the annotated location of one
object at the first frame and proposes a direction and evidence
interval. Benchmark tracks provide independent target identity and
positions at four checkpoints. The answer task is derived from these
tracks. It is separate from the benchmark's official tracking and QA
leaderboards.
[Prior native video experiment](../motion-observer/result.md) ·
[Perception Test release and tracking schema](https://github.com/google-deepmind/perception_test/tree/3938d2f1ba3a6b502025741cea4cd73c7b3bdfaf)

## Prospective roster

Use the authors' pinned single-object-tracking validation archive.
Exclude earlier X-31 validation sources, moving cameras, cup games,
masked or invalid tracks, and intervals extending beyond published
cuts or decoded video clocks. Use four consecutive annotation
checkpoints at exact 30-frame steps, with metadata fixed at 30 fps.
Every box has width and height from 0.05 through 0.55 in normalized
image coordinates. Quantize boxes to integer millionths. The reference
moves up or down when exactly one interval has vertical center
displacement at least 0.075 of the image height and each other
interval has displacement at most 0.025. The no-event class requires
all three vertical displacements at most 0.025 and one horizontal
displacement at least 0.075 of the image width.

Order eligible track windows by the custody hash rule. Enroll six
from each class on distinct source videos, or the largest balanced
quota of at least four within the fixed range and attempt budgets.
Label and select before candidate output. The categorical margins,
static cameras and object-size filters define a development panel.
No-event refers to these three sampled vertical displacements.

## Input and comparisons

Decode 31 RGB frames from the inclusive 91-frame source interval by
taking every third frame. Resize them to a common 256 by 144 canvas.
Use positions 0, 10, 20 and 30 as the four annotation checkpoints in
the delivered order. For a separate reversal, reverse all 31 frames
and provide the released annotation for **its** first frame. Candidate
invocations receive one orientation and one starting box per clip.
Neither invocation can access the other orientation's seed, future
annotations, source-name bindings or answer keys. The reversed
direction and interval are deterministic diagnostics derived from
the same original boxes.

Compare a static seed with no image updates, an independently matched
anchor template, and a sequential tracker that follows intermediate
frames. Freeze all comparison methods before running them. Each arm
emits its four estimated boxes or missing values. Use the same
direction thresholds for each arm. A unique strong interval requires
a direction and citations to both endpoint frames. No-event requires
four available estimates with every vertical displacement within the
small threshold and cites all four checkpoints. Ambiguous or missing
estimates are abstentions.

## Answer, citation and state

Freeze projected boxes and choices before opening the independent
label key. Score exact direction, exact interval, mean checkpoint
box overlap and the conjunction of direction, interval and target
identity. For a directional claim, require at least 0.5 intersection
over union with the reference object at both cited checkpoints. For
a no-event claim require that overlap at all four. Abstention is
distinct from no-event. Score ordered and reversed responses
separately and report sources with a correct grounded answer in
both. Retain camera-frame scope and actual source ordinals in the
citation binding.

Replay the frozen estimate through Violet's existing world state.
An observation binds each supporting frame's exact pixel digest to
its source and presentation time. A claim remains unknown before an
authorized independent benchmark review. Only a correct grounded
answer can be admitted under that benchmark authority. Verify that
accepted claims retain the same supporting frame IDs and that rejected
claims remain unknown. This demonstrates source-bound admission under
available review authority.

Advance the sequential method only when at least two thirds of
source pairs succeed, at least half within every enrolled class
succeed, and paired exact grounding gains at least three sources
over independent anchor matching. The unit is a source, not an
orientation, slot or frame. The development gate provides no held
transfer or production authentication claim. Preserve the underlying
track and admission outcomes when a method falls short.
