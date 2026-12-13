# More detail improved cropped boxes but did not improve tracking

On 12 fresh small-object tracks from the Perception Test validation
release, the full frame gave the strongest result. The two crops saw
the same half-frame field at the same 256×144 model input size. The
crop that preserved more pixel detail improved mean overlap over the
reduced crop. It gained no net all-checkpoint successes over that
crop and lost one net success to the full frame.
[Protocol](protocol.md) · [Published annotations](https://github.com/google-deepmind/perception_test)

Every arm had the same correct first box. The first frame is excluded
from each post-start success and mean. A correct extent has box IoU
of at least 0.5. A correct center is within 2.5% of frame height
after accounting for the image's aspect ratio.

| View | All three correct boxes | All three correct centers | Mean later IoU | Missing later boxes |
| --- | ---: | ---: | ---: | ---: |
| Full frame | 3/12 | 4/12 | 0.422 | 2 |
| Low-detail crop | 2/12 | 2/12 | 0.271 | 9 |
| Native-detail crop | 2/12 | 3/12 | 0.369 | 8 |
| Fixed starting box | 0/12 | 0/12 | 0.159 | 0 |

The native-detail crop won one source and lost two against the
full frame. It won one and lost one against the low-detail crop.
The preregistered gain of two net successes against each learned
control was false. Keep the full frame as the control for this
checkpoint and workload. Scope any crop follow-up to a mechanism
with evidence for handling shrinking context or tracking loss.

## Containment and motion

Three targets crossed the crop boundary at one or more scored
checkpoints. Among the other nine sources, the all-three overlap
count remained 3 for full frame and 2 for each crop. Mean later
IoU was 0.4445 for the full frame, 0.2849 for the low-detail crop
and 0.3860 for the native-detail crop on these nine sources.
Exits account for only part of the crop result. This contained
subset is a retrospective diagnostic.

The benchmark supplied four upward, four downward and four
no-event cases under the frozen height and horizontal-motion
criteria. Identical strict motion readout fired on the same
box tracks regardless of the supporting evidence rule. The
center rule checks the positions cited by the motion decision.
The overlap rule also checks box extent.

| View | Exact motion with box support | Exact motion with center support |
| --- | ---: | ---: |
| Full frame | 3/12 | 4/12 |
| Low-detail crop | 2/12 | 2/12 |
| Native-detail crop | 2/12 | 3/12 |
| Fixed starting box | 0/12 | 0/12 |

The full-frame center result recovered one upward, one downward
and two no-event cases. Neither crop supported an upward case
under either rule. Independent scoring found zero supported
wrong motions under either criterion on this panel. With center
support, the full frame still had five unsupported assertions and
the native-detail crop had two. Equal or better center support
on one clip leaves many remaining failures. Keep positional and
extent evidence separate and retain abstentions.

## Custody, runtime and replay

The first source assignment had nine balanced cases because one
scarce no-event source was assigned to another class. Before
inference, the independently revised selection reserved scarce
sources first and recovered four per class. Across both attempts
it downloaded 139,514,557 bytes in 12 verified archive-member
attempts. The first assignment remains in the signed evidence.

One bounded GPU dispatch tracked 36 view-and-source pairs at
31 frames each with SAM 2.1 Hiera Tiny. It took 151.83 seconds
inside the adapter, with inference loops of 36.28, 37.45 and
40.71 seconds for the three views. Sampled peak GPU charge was
688 MiB on the RTX 3060 Laptop GPU and charge returned to zero.
The native Rust motion readout matched all 48 independently
computed strict decisions across the three views and fixed
control. The independent mapping replay checked all 36 joins
and the exact starting boxes.

An exact replay regenerated all 36 sampled views and their five
metadata files. The 123,420,672 bytes of derived RGB were released
after verifying both copies. The source clips, frozen geometry,
checksums and prediction traces bind the replay to the recorded
projector and FFmpeg build. The result is a
reference-seeded test of static crop geometry on one benchmark.
Automatic starts, moving crops, larger input tensors and other
checkpoints require separate evidence. [Machine-readable evidence](result.json)
