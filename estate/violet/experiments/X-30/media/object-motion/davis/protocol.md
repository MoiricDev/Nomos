# Can Violet pass a named object from a still frame to a video tracker?

Use Ref-DAVIS17 validation, one eligible target per sequence. Use the
original first-frame descriptions from two annotators and the release
category. Freeze the cohort before inference. Require 31 consecutive
frames starting at the described frame, and a measurable released
target mask at ordinal frames 0, 10, 20 and 30. Enroll at least 12 and at
most 18 independent sequences. Frame ordinals define this test's time
axis. Report all enrolled sources in the localization denominator.
[Published task and descriptions](https://www.mpi-inf.mpg.de/departments/computer-vision-and-machine-learning/research/video-segmentation/video-object-segmentation-with-language-referring-expressions) · [DAVIS releases](https://davischallenge.org/davis2017/code.html)

## Controlled comparisons

Use the same frozen Grounding DINO Tiny checkpoint on the original
JPEG at each of the four checkpoints. Each image supplies the release
category and two first-frame descriptions, in that order. The main
comparison uses annotator 1. Annotator 2 tests phrasing sensitivity on
the **first** frame. The detector executes one GPU microbatch of three
prompts per image. It sees no masks, target IDs or motion labels.

Compare the first category box, the first free-description box and
a category shortlist box selected by the [fixed rule](../ranking/protocol.md)
on frame 0. Reuse the exact confidence-weighted overlap chooser from
the still-image study. Separately measure top-five category coverage.
For subsequent checkpoints compare repeated free-description and
mapped detections, and SAM 2.1 Hiera Tiny streaming tracking seeded
with either detector's first-frame box. The annotation-box seed is a
diagnostic control for the tracker. Score absent detector boxes or
absent tracker masks as missing. The tracker receives ordered raw
RGB sized 256×144, no text, and exactly one starting box per source
in each independent sandbox. Box coordinates remain relative to the
image dimensions. Report any model pretraining overlap as unknown.

## Evidence and decision

Primary localization measures are frame-0 IoU at least 0.5,
mean IoU over the three later checkpoints with missing scored zero,
and paired success on all three later checkpoints at IoU at least 0.5.
Report the latter additionally conditional on a correct frame-0 box.
For a comparison with an automatic detector start to qualify for a
new external-footage test, require a correct frame-0 box and all
three later boxes on at least two thirds of all sequences. To advance
tracking as a benefit of the composition, require at least two net
paired gains in all-four support over the corresponding repeated
detector. Compare all arms on the same enrolled sources. Report paired
wins and losses even for a missed gate.

For image-plane vertical motion, derive labels from the released mask
boxes. A quiet interval moves the box center at most 2.5% of frame
height. A strict event moves it at least 7.5% in exactly one interval,
with every other interval quiet. All-quiet gives no event. A dominant
event moves it at least 7.5% in the strongest interval and exceeds the
second strongest by at least five percentage points. Measure strict
and dominant predictions on the same strict-defined truth subset,
with exact direction, interval and IoU at least one half at the two
cited endpoints. A no-event claim needs four supported boxes. Report
strict undefined cases and each policy's unsupported assertions as
well. Tracker seeds and incidental camera motion can influence these
readouts. Claims about physical motion, arbitrary video understanding,
and official DAVIS mask-segmentation leaderboard scores are outside
this measurement.

One detector dispatch and one tracking dispatch, at most 72 queried
images and 54 tracked seed/sequence pairs. Retain the reference
commitment, source frame identities, frozen candidate traces, score
replay, and measured wall time and memory by stage.
