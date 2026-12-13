# Can a separate image-text scorer choose among the same boxes?

On the previous 24-image panel the Grounding DINO category query
returned the intended object among its first five boxes on 47 of 48
trials. Its full descriptions ranked 23 correct boxes first.
This study keeps the category shortlist fixed and tests whether a
separate image-text scorer can choose from it. [Previous result](../referring/result.md)

## Paired, disjoint input

Use 24 new RefCOCOg UMD test images with the earlier same-category
pair rule and the new hash domain `violet-x30-referring-rank-umd-test-v1`.
Exclude all prior image IDs, encoded image hashes and released
descriptions. Require the released boxes to be distinct and non-crowd.
Enroll 12 person images and 12 other-category images, with the same
download and image extent bounds. Report the complete enrolled
denominator, including images where the shortlist misses a target.
[Prior enrollment protocol](../referring/protocol.md) · [Release](https://github.com/lichengunc/refer)

Run the existing Grounding DINO Tiny adapter once on the identical
JPEG with three prompts, one category and two released descriptions.
For the fixed shortlist take the first five distinct category boxes
without a confidence floor. Stage only those normalized boxes, the
original image and the three prompts for the ranking adapter. It
receives neither the free-description detector predictions nor the
benchmark annotations. It returns scores for the original boxes,
without moving or enlarging a selected box in the output.

## Fixed comparisons

| Method | Which box it chooses |
| --- | --- |
| Category order | First box of the shared detector shortlist |
| Free description | First box from Grounding DINO using the description, with an unrestricted proposal set |
| Description proposals mapped to the shortlist | Shortlist box maximizing the product of IoU and detector confidence over the five free-description proposals |
| Contrastive image-text scorer | Shortlist box with the best mean cosine similarity across two visual views |

All detector comparators use the raw score order. There is no
confidence floor in the primary comparison because contrastive
similarity provides a relative choice. Record a matched
category-only contrastive choice and the two view-specific choices
as diagnostics. For fixed-set ties use the original shortlist order.
Process both descriptions independently even when they select the
same box. The label is correct at a box IoU of at least one half.

Use the pinned LAION CLIP ViT-B/32 checkpoint at revision
`1a25a446712ba5ee05982a381eed697ef9b435cf` in BF16. The text prefix
is `a photo of ` for every prompt. The first view shows a tight
crop of the candidate with aspect preserved. The second preserves
the whole image while blurring other regions with a fixed radius
equivalent to 16 pixels on the 224-pixel input. Both use a square
canvas filled with the checkpoint's mean RGB. The adapter emits
FP32-normalized cosine similarities rounded into millionths.
Compare the sum of the two integer scores for the primary choice.
This is a crop-and-blur comparison inspired by ReCLIP, with one
checkpoint and no explicit relation parser. [Published checkpoint](https://huggingface.co/laion/CLIP-ViT-B-32-laion2B-s34B-b79K) · [ReCLIP](https://aclanthology.org/2022.acl-long.357/)

## Evidence and gate

Score exact target selection, both-target success per source,
selection of the other same-category object, and the paired
counts won and lost against each baseline. Independently compute
the number of targets and images covered by the category shortlist.
Show paired success among fully covered images as a diagnostic
alongside the complete panel. Reorder scores and prompt rows as a
wire check and join by opaque identity and frozen box indices.

Advance the combined visual scorer to a new follow-up if it
selects both objects on at least 12 of 24 images and at least
four in each stratum. It must gain at least four correct targets
and at least three both-correct images over the best admissible
baseline for each metric. Compare against category order, free
description and mapped description proposals. Use each baseline's
overall result rather than an answer-dependent choice between them.
One bounded detector dispatch and one bounded ranker dispatch
measure separate latency and device-memory cost. These held still
images test supplied descriptions. Tracker transfer, additional
source families and checkpoint training overlap remain open.
