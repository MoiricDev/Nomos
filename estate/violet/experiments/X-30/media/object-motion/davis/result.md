# Violet can hand off named objects on Ref-DAVIS17

Grounding DINO chose a first-frame box for the right object in 17 of 18
benchmark videos with each of its two description-based methods. SAM 2
kept the object supported at all four sampled checkpoints in 16 videos.
The same detector used independently at each checkpoint succeeded in 15.
Giving the tracker a box from the published mask raised its result to 17.
The video study used published first-frame descriptions and released
frame-level masks. [Protocol](protocol.md) · [Ref-DAVIS](https://www.mpi-inf.mpg.de/departments/computer-vision-and-machine-learning/research/video-segmentation/video-object-segmentation-with-language-referring-expressions)

A correct box shared at least half of its union area with the reference
box. Mean overlap at later checkpoints includes missing boxes as zero.

| Method | Correct start | Correct at all 4 | Mean later overlap |
| --- | ---: | ---: | ---: |
| Free description detector at each checkpoint | 17/18 | 15/18 | 0.902 |
| Mapped description detector at each checkpoint | 17/18 | 15/18 | 0.915 |
| SAM 2 from the free description box | 17/18 | 16/18 | 0.833 |
| SAM 2 from the mapped description box | 17/18 | 16/18 | 0.833 |
| SAM 2 from the annotation box | 18/18 | 17/18 | 0.881 |

Each seeded tracker gained one all-checkpoint success and lost none
against its matched independent detector. Both exceeded the 12-of-18
localization gate for a new external-footage trial, and both fell short
of the two-net-gain criterion for promoting tracking over redetection.
The repeated mapped detector had the highest mean overlap. Keep simple
redetection as the control and keep the tracker as an experimental arm.
These measurements cover four checkpoints per clip. The tracker saw all
31 source frames and could be evaluated separately on denser labels.

## What the descriptions contributed

The first category box started correctly in 14 videos. The category's
first five boxes included the target on all 18 first frames and 71
of the 72 total checkpoints. For the primary wording, free and mapped
selection succeeded on the same 17 starts. With the second published
description, mapping succeeded in 17 clips and free selection in 15.
Both wording treatments used the same detector checkpoint. The
independent exact-rational replay reproduced all 144 description
decisions across 72 images. [Still-image comparison](../ranking/result.md)

Reacquired first-frame masks matched their original hashes and all 18
first-frame boxes. The published semantic class covered 95.66% to 100%
of each corresponding instance's pixels. The detector received that
released category and the descriptions, which bounds the claim to
localizing a given named target.

## What the motion test could measure

Of 30 validation sources, 29 met the intake criteria. Their published
mask boxes yielded six quiet examples and no strict up or down event
over the prescribed four checkpoints. The frozen 18-source panel
contains two quiet examples and 16 with undefined strict truth.
Every method supported both quiet cases. The dominant annotation rule
provided one upward event as a secondary diagnostic. Both redetectors,
the mapped-seeded tracker and the reference-seeded tracker recovered
it with their dominant readout. The free-seeded tracker abstained.
The detector-seeded trackers each produced one geometrically
unsupported assertion under the dominant rule and zero under the strict
rule. A motion-qualified comparison needs adequate positive and negative
support in its benchmark and a separate test of interpretation.

## Cost and replay

One RTX 3060 Laptop GPU dispatch queried 72 original JPEGs with three
prompts per image. It took 44.92 seconds inside the adapter, including
19.49 seconds in the inference loop, and peaked at 1,692 MiB of
sampled device charge. Tracking took 218.90 adapter seconds for 54
clip-and-seed pairs across three separately isolated lanes. The
tracking inference loops took 180.61 seconds in total and peaked at
688 MiB of sampled device charge. The worker read back zero device
charge at the end of both dispatches. GPU work was sequential under
the single bounded worker. Detector prompts were microbatched in
triples. The per-arm timing includes streaming all 31 frames for SAM 2
and four checkpoints for the repeated detector.

The initial detector attempt rejected a width of 1,152 pixels under
the earlier 1,024-pixel still-image contract before inference. The
retry used the identical enrolled images and prompts with a
DAVIS-specific width bound. Candidate outputs, reference commitments,
scoring receipts and terminal failures are hash-bound.
[Machine-readable evidence](result.json)
