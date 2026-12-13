# A simpler motion rule recovered six clips from the same tracks

The three rules received the same four vertical box centers from
SAM 2 on 30 previously scored Perception Test clips. The tracker
had the released starting box in each view. Each rule used the
original tracking boxes when citing evidence. A clip passed when
both playback directions had the exact answer and sufficient overlap
on the cited boxes. All comparisons reused sealed frames and tracks.
[Protocol](protocol.md) · [Perception Test](https://arxiv.org/abs/2305.13786)

| Motion rule | 18-clip tracking panel | 12-clip named-target panel | Total grounded clip pairs | Wrong answers across 60 views | Abstentions across 60 views |
| --- | ---: | ---: | ---: | ---: | ---: |
| Strict | 9 | 4 | 13 | 1 | 19 |
| Dominant interval | 11 | 8 | 19 | 2 | 9 |
| Nearest feasible trajectory | 11 | 9 | 20 | 3 | 7 |

Under the strict rule, the most common reason to abstain was that
motion spilled into several intervals. This happened in 11 of 60
views. Five no-event views exceeded the quiet threshold, two views
had missing centers, and one directional view fell short of the
strong-motion threshold. The dominant-interval rule let a sufficiently
clear leading interval carry the call. Its largest gain was on
downward-source clips, from six to all ten.

The nearest-trajectory method recovered seven clip pairs over strict
and lost zero. Against dominant interval it added three and lost two.
It missed the required two-pair net advantage over dominant and
increased wrong answers relative to strict. One previously unanswered
view received a directional claim when the release indicated no
vertical event. A small feasible correction can make an incorrect
answer plausible. Keep strict as the current operational rule and
carry dominant interval forward as the simpler development
comparison. These results were obtained on two reused development
panels.

## How much error came from the motion rule?

The same tracking boxes had sufficient overlap at the true checkpoints
in both views of 22 clips. Even a perfect motion reader could ground
at most those 22 clips with the frozen citations. Dominant interval
grounded 19 and nearest trajectory grounded 20. At least one rule
grounded each of the 22. This last count assumes access to the answer
when routing and is a diagnostic ceiling for the observed rules.

Using the released box centers for all four checkpoints yielded 60
correct grounded views for all three rules. Those same centers
define the labels, so the result checks the wiring and units. On the
58 complete tracker views, a trajectory corresponding to the true
answer was within the 1.25-percentage-point center budget on 50.
The remaining eight complete views required a larger change.

## Reproducibility

Two isolated Rust invocations produced byte-identical predictions
from opaque IDs and box centers. A separate grader reread the original
Perception Test annotations and verified all 120 rows using a
difference-constraint formulation. Its image-boundary audit added
explicit clipping and confirmed identical results. The previous Rust
scores for three panels also reproduced byte for byte. [Evidence and receipt identities](result.json)
