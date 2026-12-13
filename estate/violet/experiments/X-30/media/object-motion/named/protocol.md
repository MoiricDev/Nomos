# Can Violet follow a named object without an annotated starting box?

On the prior Perception Test panel, SAM 2 grounded both playback
directions on nine of 18 sources given a reference starting box.
This experiment makes the initial localization a separate observable
step. The source supplies a released object name. An image detector
proposes where that object is, and a tracker can carry that proposal
across subsequent frames. [Prior result](../learned/result.md)

## Panel and inputs

Use the same official release, source motion rules and RGB schedule
as the preceding [object-motion study](../protocol.md). Exclude both
prior object-motion cohorts and the X-31 sources. Hash candidate
enrollment with the domain `violet-x30-named-object-motion-v1`.
Lowercase the published track label, replace hyphens with spaces
and normalize whitespace. Only accept 2–60 ASCII characters made
of letters, digits and spaces, with one occurrence of the normalized
label in the entire released track roster for that source. The
released label remains the query in both playback directions.

Enroll six distinct sources per class or the largest balanced
quota of at least four. The first acquisition stopped at three
eligible no-event sources under the 24 MiB limit. Before inference,
the named-object source limit increased to 26 MiB to qualify the
fourth released source. Preserve the first acquisition and the
unchanged 400 MiB transfer and 30-attempt limits. Eligibility uses
released labels. A blind first-frame review separately checks
whether the name visibly identifies one thing at both starting
frames. Report any ambiguity and keep the prospective roster in
the denominator.

Each candidate sees one orientation at a time. Grounding DINO Tiny
gets the object name and the four checkpoint images. SAM 2.1 Hiera
Tiny gets the 31 frames and one box from that orientation. The
reference-box comparison has its own sandbox, and cannot inform
detection or the detector-seeded tracker. Future annotations,
the other orientation and scorer details stay outside inference.
[Grounding DINO model release](https://huggingface.co/IDEA-Research/grounding-dino-tiny)

## Comparisons

Freeze the released Grounding DINO checkpoint, BF16 evaluation and
0.40 box confidence threshold. Keep at most five distinct boxes per
checkpoint in confidence order. No qualifying box means unknown.
Evaluate all arms with the existing motion thresholds and exact
checkpoint citation rule.

| Arm | Public localization inputs | Track used for motion |
| --- | --- | --- |
| Static detector seed | Highest confidence at the first frame | Same box at every checkpoint |
| Independent detections | Four checkpoint proposal lists | Highest confidence at each checkpoint |
| Associated detections | Same four lists | Maximize confidence sum plus 0.35 times adjacent box IoU, with deterministic ties |
| Detector-seeded SAM 2 | Same first-frame detector box | SAM 2 temporal masks across the 31 frames |
| Reference-seeded SAM 2 | Released starting box in a separate diagnostic | Same tracker |

An empty detector list gives an unknown checkpoint. The associated
control breaks the continuity term across an unknown checkpoint.
A missing first-frame detection makes the proposed detector track
unknown. Keep every missing estimate in the denominators.

## Decision

Score initial-box IoU, post-seed box overlap, exact motion, and
grounding for each orientation. The primary unit is a source with
both orientations grounded. Advance if the detector-seeded tracker
grounds at least two thirds of sources, at least half of every class,
and adds at least three grounded pairs over the strongest
detector-only control. Keep the released-box arm as a diagnostic
of the starting-box dependency. Run each method in the same memory
envelope on the qualified RTX 3060 worker and record detector,
tracker, and full dispatch costs. This comparison reuses the same
four-checkpoint detection pass for the detector-only and combined
arms. A positive result would still need a cost-matched follow-up
and a fresh source family.
