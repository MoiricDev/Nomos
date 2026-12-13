# Detector proposals matched by description led the fixed-box comparison

The category detector proposed five boxes per image on 24 source-disjoint
RefCOCOg UMD test images. Across the two annotated objects per
source, at least one box met the half-IoU rule for **all 48 targets**.
This ceiling uses the release annotations after inference. Every
fixed-box rule had a viable choice for both descriptions on every
image. [Protocol](protocol.md) · [RefCOCOg release](https://github.com/lichengunc/refer)

| Choice rule | Correct targets | Images with both correct |
| --- | ---: | ---: |
| First box for the shared category | 19/48 | 0/24 |
| Free Grounding DINO description | 32/48 | 10/24 |
| Grounding DINO description mapped to the category shortlist | **34/48** | **12/24** |
| CLIP tight crop | 30/48 | 11/24 |
| CLIP blurred context | 25/48 | 7/24 |
| CLIP mean of crop and blurred context | 28/48 | 7/24 |
| CLIP with the shared category | 21/48 | 0/24 |

The strongest rule reused the description detector's proposals. It
selected the category box with the best overlap weighted by description
confidence. It found both targets on six person images and six
other-category images. Relative to free description detection it
gained both targets on three images and lost both-target success on
one. The result is a development comparison on this panel. The
fixed-box mapping and the free detector used the same Grounding DINO
dispatch.

The registered CLIP combination gained three paired successes over
the mapped detector on individual images and lost eight. It gained
six individual targets and lost 12. It missed the advancement gate.
It selected the other annotated object on 11 trials, including both
swaps on one image. The crop-only view ranked better than the blurred
view and the average on this panel. These views test a specific way
of presenting context to one checkpoint. The outcome leaves learned
or explicit spatial relationships open.

The selected Rust output carries the original proposal index
for each fixed-set choice. An exact-rational independent grader matched
all 336 decisions across 48 targets and seven methods against the pinned
annotations. Reversing case and prompt row order yielded the same
choice file. Changing the shortlist order without changing the
detector binding was rejected. The previous motion readout also
reproduced its sealed output byte for byte.

## Resource comparison

The detector worker took 34.32 seconds and peaked at 2.29 GiB of
sampled GPU memory. The CLIP worker took 27.73 seconds, including
startup, input checks and 1.89 seconds of in-sandbox inference.
It peaked at 548 MiB of sampled GPU memory. Both used the RTX 3060
Laptop GPU and returned GPU memory charge to baseline. CLIP scored
240 rendered views, two for each of five boxes on 24 images. Its
151,277,313-parameter model is a separate checkpoint. The detector
mapping uses the proposal pass already needed by the comparison.
[Evidence and receipt identities](result.json)
