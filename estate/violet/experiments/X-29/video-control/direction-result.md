# What matching frames reveal about direction

V-JEPA 2's released video action head preferred the correct direction on
all 12 ordered clips when choosing between “moving something up” and
“moving something down.” Reversing the same frames reversed its preference
on all 12. Reversing only the interior frames, with the original first and
last images held fixed, preserved that preference on only two clips. The
head uses interior frame order on this panel. A small untrained pixel
matcher nearly reproduced the directional outcomes at much lower CPU
cost. [Frozen protocol](direction-protocol.md)

## Same pictures, different order

The panel uses six clips per class from the pinned Something-Something V2
validation archive, drawn in archive order after the eligibility checks.
All 12 source IDs are new to this Violet comparison and absent from the
released training annotations. A separate archive scan independently
reproduced the eligibility order, source bytes and exact sampled RGB.
Exposure during broader encoder pretraining is unknown. Each observer
received the same 16 RGB samples with source labels outside inference.
[Dataset and release provenance](result.md)

| Reference for the comparison | V-JEPA 2, two labels | Pixel motion, two labels |
| --- | ---: | ---: |
| Ordered, original released direction | 12 / 12 | 11 / 12 |
| Reversed, synthetic inverse direction | 12 / 12 | 11 / 12 |
| Interior reversal, original direction retained | 2 / 12 | 2 / 12 |
| Both ordered and reversed references met on the same clip | 12 / 12 | 11 / 12 |

The head passed both registered screens. Six clips per class met both
direction references. Interior reversal lost 10 originally correct
preferences and gained zero. Its original-direction logit margin fell
for all 12, by a median 11.33 logit units. All 12 encoder digests changed
in each temporal intervention. The interior reversal introduces two
unusual jumps. The resulting preferences describe sensitivity to this
intervention. Only the ordered input carries the benchmark action label.

The pixel matcher lost 10 originally correct preferences and gained one
after interior reversal. For original downward clips, both observers
were correct on six of six. For original upward clips, the head was
correct on six of six and the matcher on five of six. The paired ordered
result has 11 joint successes and one success unique to the head.
Exact reversal flips the pixel matcher’s votes by construction.
Its ordered result is the evidence that its motion estimate agreed
with the original action labels. The pixel trace also passed both
numeric screens under the same thresholds.
[Block-matching method](direction-pixels/README.md)

The released head also scored **9/12 top one and 11/12 top five** on
the original clips among 174 action labels. The pixel matcher reports
only vertical direction. Camera motion and foreground motion can both
vote. The head's extra label range is a separate capability, which
requires its own matched baseline before attributing a wider action
advantage to learned weights. This inference path uses the encoder,
attentive pooler and classifier. It bypasses the latent predictor,
and the intervention does not localize the effect to particular weights.

## Execution and evidence

| Observer | CPU allocation | Candidate elapsed time for all 36 views |
| --- | ---: | ---: |
| V-JEPA 2 ViT-L/16, released FP32 sequence classifier | 4 physical cores | 421.68 s |
| Signed grayscale block matching, Rust 1.100 release | 1 physical core | 1.07 s |

Both times include sandbox startup and output hashes. The model time
includes checkpoint load and all 36 forward passes. The pixel matcher
reuses displacement estimates for adjacent frame pairs that recur across
conditions. The separately bounded pixel stage, including tests and
compilation, took 15.49 s. Decoding preceded both candidate timers. The
learned head's ordered median was 11.11 s per view. The recorded timing
compares these implementations for this workload. Each performs a
different amount of work.

The stage, native inference, native score, pixel control and pixel score
have complete FabricO11y coverage under entries **2122–2126**. Independent
replay checks all 36 rows per observer against the candidate manifest,
including RGB extents, the actual bytes under each permutation and the
registered direction comparisons. The native observer publishes top
five IDs and the two directional logits. The independent scorer can
reproduce ranks one through five against the reference and compare the
two emitted logits. Pixel vote arithmetic was independently checked,
with the emitted vote counts as inputs.
[Aggregate metrics, source revisions and hash addresses](direction-result.json)

The retained WEBM files reproduce the decoded inputs. For a replay, run
`stage.decode` with the recorded FFmpeg and FFprobe 8.1.3 build on each
retained clip. Verify the sample indices in `projection.json` and
write the resulting packed RGB24 to a fresh candidate directory using
the IDs and digests in `input/clips.json`. Keep the target key outside
the candidate directory.

Violet has a concrete motion observation for a narrow class of evidence:
the direction of motion in a source-bound segment. Start with the direct
pixel measurement for that cue and test a learned observer separately
when choosing among a broader set of actions. Keep frame times, the
observation method, the object or region under discussion, and any
disagreement with the measured cue attached to the proposed claim.
The transfer question is whether those observations improve answers and
independently supported citations on new video questions.
[Current video grounding evidence](../../X-30/media/nextgqa-directed-result.md)
