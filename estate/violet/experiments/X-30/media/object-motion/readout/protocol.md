# Separate box-center noise from the motion rule

The earlier named-target experiment found adequate overlap at the
true checkpoints in 10 of 12 sources when the correct starting box
was supplied. Its motion answers matched in both directions on four.
This follow-up asks whether the four-checkpoint motion rule is
rejecting recoverable tracks. It reuses preexisting observations,
so any gain qualifies a method for a fresh test. [Named-target result](../named/result.md)

## Inputs and methods

Use the frozen reference-seeded SAM 2 tracks from the 18-source
learned-tracking panel and the disjoint 12-source named-target panel.
Neither panel supplies class labels, clip IDs, timestamps, widths,
heights or reference boxes to the motion methods. Each method sees
an opaque row ID and four vertical centers in playback order.
Missing centers cause abstention. No visual inference is rerun.

Use doubled integer centers `y0 + y1` from the existing boxes.
One unit is half a millionth of the image height. Preserve the
quiet boundary of 50,000 and the directional boundary of 150,000
in doubled units. Compare these fixed methods.

| Method | Decision |
| --- | --- |
| Strict interval rule | Require all quiet intervals for no-event, or one strong interval with all others quiet. |
| Dominant interval | Make the same no-event call. For a directional call, require a strongest interval at the strong boundary or above and a lead of at least 100,000 over the next-largest absolute displacement. |
| Nearest feasible trajectory | For each of the seven possible answers, find the smallest maximum center change that makes the strict intervals feasible. Choose the unique nearest answer at a radius of at most 25,000 units, or 1.25 percentage points of image height per center. Abstain for a tie. |

The correction budget is half the quiet displacement boundary. Two
opposite endpoint corrections at that radius can change an interval
by the full quiet boundary. To test an answer at a fixed radius,
intersect each center's allowed domain with the positions reachable
from the previous center under the corresponding interval rule.
These reachable positions form one integer interval at each step.
Binary search finds the minimum radius. Keep the original tracking
boxes for all citations and grading. The feasible trajectory is a
decision aid and adds no new observation.

## Grading and decision

Keep exact direction, exact interval, at least half box overlap
at the original annotated support checkpoints, and the requirement
to pass in both orientations. Reread the published track for
independent labels and citation checking. Replay the strict rule
on the four released centers as a separate oracle control. Those
centers also define the labels, so this checks wiring and boundary
conventions. For two panels separately and pooled, report exact
and grounded pairs, abstentions, wrong answered orientations,
paired wins and losses, and results by original motion class.
Use the frozen boxes and released tracks to identify whether changes
are within the declared correction radius and how much mismatch
remains when the true interval is supplied to the verifier.

The nearest-trajectory method warrants a fresh test only with a net
gain of four grounded pairs over strict, a positive net in each
panel, a directional gain, at most one pair lost, no increase in
wrong answered orientations, and a net gain of at least two over
the dominant-interval control. The enrolled sources have already
informed the investigation. Results concern this derived camera-frame
task at sampled checkpoints. [Learned-tracking result](../learned/result.md) · [Perception Test](https://arxiv.org/abs/2305.13786)
