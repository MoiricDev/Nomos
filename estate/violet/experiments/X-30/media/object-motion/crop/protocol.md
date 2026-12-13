# Does preserving detail help SAM 2 track a small object?

The prior creator-footage pilot found that a tracker could estimate
the position of a small graphic within a few pixels while missing
every required box overlap. This comparison separates field of view
from preserved pixel detail using the same tracker and the same
reference box across three input views.
[Creator result](../creator/result.md) · [Perception Test release](https://github.com/google-deepmind/perception_test)

## Fresh paired sources

Use official Perception Test single-object tracking validation boxes.
Exclude all earlier Perception Test motion-study and X-31 native
source IDs. Use the registered motion window convention with four
published boxes 30 frames apart and 31 sampled source frames spaced
three ordinals apart. Respect the published cuts. Require a fixed
camera, full visibility at the four landmarks, and a native video
at 512×288 or larger with 30 fps and no rotation. One track and
window per source. Require both first-box sides between 1.5% and
20% of their image axes, with at most 1.5% of image area in the
first box and 4% in each subsequent box. Use comparable small objects
without requiring that future labels lie in the crop.

Enroll four sources per strict vertical-motion class (up, down and
no event) in a SHA-256 ordered roster with domain
`violet-x30-small-object-crop-v1`. If resource or data bounds require
a balanced fallback, use three per class. Reserve the four scarce
no-event sources before filling up and down in hash order within
each class. The initial assignment allowed one overlap and enrolled
nine. Preserve its record and reuse its already acquired source bytes
when repairing the assignment before any inference. For an event, exactly one
interval moves the box center by at least 7.5% of image height and
each other interval moves it at most 2.5%. A no-event control must
have every vertical interval within 2.5% and some horizontal
interval at least 7.5% of image width. Freeze the reference and
report all enrolled sources. [Prior annotation rules](../protocol.md)

## Pixel controls

Project the same sampled video to a 512×288 area-resampled RGB
canvas. Define a static half-width, half-height crop around the
first reference box center. Snap its origin to the 256×144 grid
using nearest rounding and clamp it to the frame. The crop never
receives a future box or a label.

| Arm | Pixels delivered to SAM 2 |
| --- | --- |
| Full frame | 256×144, the rounded mean of each exact 2×2 tile in the source projection |
| Low-detail crop | Identical half-frame field of view drawn from the full-frame pixels and magnified using exact 2×2 replication |
| Native-detail crop | Identical half-frame field of view drawn directly from the 512×288 projection at 256×144 |

The crop pair keeps framing, mapping and model tensor sizes
identical. The full frame shares the reduced information with
the low-detail crop. Use one exact same-reference seed projected
into each view. The first box is given, so primary tracking scores
use only the three later checkpoints. Map crops back to full-frame
coordinates before grading. Omit a box when the tracker reports
unknown. A retained first box gives a fixed-position control.
A target exiting the crop stays in the denominator and is reported
as a diagnostic. The direct crop uses twice as many samples per
axis as the reduced one over their common field.

## Evidence and decision

Report all-three post-start box support at IoU at least 0.5,
mean later IoU with missing scored zero and paired gain/loss by source.
Report the parallel center-only support rule with displacement at
most 2.5% of the 16:9 projection's height in Euclidean distance,
and raw center errors. For both rules separately report exact motion
direction and interval with support at both cited endpoints or all
four for no event. Use the incumbent strict motion readout.
The reference boxes remain hidden until outputs are sealed.

Treat a gain of at least two net all-three box successes over each
other learned arm as evidence to carry native-detail cropping to an
independent follow-up. Keep paired losses, center effects, crop exits,
and silent motion mistakes visible. The result concerns reference-seeded
small-object tracking on one benchmark. It does not qualify independent
object selection or characterize full-video understanding.

Reuse the pinned SAM 2.1 Hiera Tiny release in three isolated lanes
within one current-boot GPU qualification and one bounded dispatch.
Keep selected original videos and per-stage digest evidence. Rebuild
and compare derivative frame streams before retiring them.
