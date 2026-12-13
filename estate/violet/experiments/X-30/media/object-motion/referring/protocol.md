# Can a released description select which object Violet should follow?

In the earlier named-object test a reviewer judged only three of
12 clips to have a visibly unique name at both starting frames.
This separate experiment asks whether genuine referring language
can select the intended object when two visible objects share a
category. The inputs are still images from the RefCOCOg UMD test
set and its released human expressions. This measures selection
before tracking. [Named-object result](../named/result.md) · [Original annotations and split](https://github.com/lichengunc/refer)

## Enroll a paired test

Take data from a pinned UMD test metadata snapshot and the original
COCO 2014 image files served over HTTPS. Require both released
target annotations on the same image, with different annotation
identities and the same COCO category. Use valid, non-crowd boxes
that cover 5%–80% of the image in each dimension. Require at least
a two-pixel separation on one axis. Under the half-IoU rule these
boxes cannot both be correct for a single predicted rectangle.

For each object, select the lowest released sentence identifier
that yields 3–24 space-separated ASCII alphanumeric words after
lowercasing and collapsing whitespace. The two descriptions must
differ from each other and from the category name. Freeze the
selected text and identity before inference. Select one pair per
image using the registered SHA-256 ordering. Enroll up to 12
images whose category is person and 12 with another category.
Declare a balanced minimum of eight per stratum. The source intake
allows at most 36 original JPEG attempts and 64 MiB total transfer.
Accept decoded images from 96 to 1024 pixels per dimension, with
at most 3 MiB per JPEG. Retain acquisition and conformance evidence.

## Change the text while fixing everything else

| Query | Information about the target |
| --- | --- |
| Released COCO category | The same one- or two-word noun for both objects |
| Published description A | Language referring to one released object |
| Published description B | Language referring to the other released object |

Send the same original JPEG with the three prompts to the same
pinned Grounding DINO Tiny detector in one GPU batch. Preserve the
native aspect ratio at the named-object detector's resize bounds
and retain the five highest distinct normalized boxes per prompt.
Freeze the primary confidence floor at 400,000 parts per million.
Keep the raw top result without a floor and the best-of-five
overlap as diagnostics. Treat no qualifying box as an abstention.
The category decision is read once and assessed unchanged against
both targets. Candidate input contains pixels and opaque prompt IDs
with text. It excludes target boxes and the private crosswalk.
[Grounding DINO publication](https://arxiv.org/abs/2303.05499)

## Decide using both objects in the same image

The primary unit is an image where both natural descriptions yield
a top box with at least half IoU with their respective targets.
Independently reread source boxes and description identities.
Report individual correct results, wrong selections of the other
same-category object, abstentions, and paired wins or losses against
the category result. A separate reviewer sees only the images and
descriptions. Record whether each description has one visible
interpretation and where the reviewer places that object, then
compare with the label after the review is frozen. Use this check
as a diagnostic and keep the complete enrolled panel in the score.
Advance the descriptive input for a follow-up
if it localizes both objects in at least half of images, reaches
one third in each stratum, and adds at least 12 net correct targets
over the category. This tests a provided description on a derived
subset of a published benchmark. Automatic description writing
and transfer to moving or creator footage require separate evidence.
