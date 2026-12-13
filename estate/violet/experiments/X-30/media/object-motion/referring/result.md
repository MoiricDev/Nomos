# The detector supplied strong candidate boxes and weak final choices

The fresh RefCOCOg panel had 24 images. Each contained two separately
annotated objects in the same category, with a published human
description for each. Grounding DINO Tiny saw identical pixels for
the category query and the two descriptions. It had to put the
correct object's rectangle first. A box passed at half IoU with the
release annotation, with the same 0.40 confidence floor as the
named-object experiment. [Protocol](protocol.md) · [RefCOCOg data and splits](https://github.com/lichengunc/refer)

| Query | Correct first box | Correct box among the first five without a floor | Both targets localized first in the same image |
| --- | ---: | ---: | ---: |
| Shared category | 17/48 | 47/48 | 0/24 |
| Individual released description | 23/48 | 45/48 | 5/24 |

The category query emitted one list per image. With two separate
target rectangles, the same top box cannot pass for both targets.
Its five-box shortlist contained both targets on 23 of 24 images.
Published descriptions recovered 11 targets missed by the category
and lost five the category had found. They put both objects first
on 4 of 12 person images and 1 of 12 other-category images. The
descriptive route missed all three advancement requirements.

Simply removing the confidence floor left descriptive top-one
accuracy unchanged at 23/48. The correct box was present somewhere
in the raw five-box list on 45 trials, including 22 where another
box ranked first. At the original confidence floor only 25 lists
contained the right box in their first five. The top-one rule
abstained on nine trials, selected the other annotated object on
six, and selected another box on ten.

## Separate the language from the ranking

One blinded reviewer saw only the stills and the released descriptions.
They found a single plausible interpretation for 44 of 48 descriptions
and marked a point inside the labeled target on 43. There were 19
images with such agreement on both targets. The detector picked both
objects on five of those 19. The weakest link on this panel remained
box selection after producing proposals. Those proposals provide
a development input for a separately tested description-conditioned
ranker. The shortlist coverage assumes retrospective access to
the label and establishes no ranker accuracy.

## Execution and evidence

The 24 original JPEGs and annotation snapshot used 8,682,534 bytes
of tracked transfer. An isolated GPU lane decoded each original
image once and evaluated the three prompts in one BF16 batch. The
worker finished in 32.98 seconds on the RTX 3060 Laptop GPU, with
1.91 GiB sampled peak GPU memory. Its in-sandbox inference took
6.05 seconds after model loading. The prior Grounding DINO Tiny
release was reused without downloading new weights.

The independent grader reread the released target annotations
and matched all 48 classifications and top-five checks against
an exact-rational overlap replay. The blind review was frozen
before candidate outputs. Its one reviewer and the 24-image
subset limit broader conclusions. This measures supplied descriptions
on still photographs. Moving shots and automatic description writing
remain open. [Evidence and receipt identities](result.json) · [Grounding DINO publication](https://arxiv.org/abs/2303.05499)
