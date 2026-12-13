# The video observer reacted to order without improving answers

SmolVLM2's native video path processed all 102 requests on three fresh
NExT-GQA development videos. Reversing six interior frames while keeping
both endpoints fixed changed all 48 paired sets of answer or evidence
logits. Two of six submitted choices and one of six citations changed.
Chronological frames produced **zero correct answers and zero grounded
answers**. The interior-reversed and question-only conditions also
produced zero correct answers. The registered advancement screen failed.
[Matched experiment protocol](protocol.md)

## Where the evidence ran out

| Condition | Correct answer | Citation meets both timing thresholds | Cited frames support the answer | Correct, supported and localized |
| --- | ---: | ---: | ---: | ---: |
| Chronological video | 0 / 6 | 1 / 6 | 0 / 6 | 0 / 6 |
| Same frames, interior reversed | 0 / 6 | 1 / 6 | 0 / 6 | 0 / 6 |
| Question only | 0 / 6 | No citation | No citation | No citation |

All six questions had one quarter that could meet both overlap
thresholds against a published supporting interval. Before inference, a
reviewer saw the eight chronological frames from that quarter and the
answer options with the key withheld. The sampled frames visibly
supported the keyed choice on **two of six questions**, on two different
videos. On the other four, the timing address alone did not establish
what the question asked. A fresh independent reviewer later examined
only the cited frames. None of the 12 selected visual views supported
the keyed choice.

We also checked every frozen answer following inference. The
geometry-qualified quarter gave **one correct answer in each visual
arm**. Allowing an answer from any of the four quarters kept each arm
at one. The candidate missed the right answer when it chose its own
citation, and selecting the annotation's interval could have corrected
only one of those misses. The diagnostic combined existing scores
with information unavailable to the candidate and carries no
additional model prediction.

The separate SSv2 direction probe delivered both orders of two clips.
With down and up among the choices, all four visual replies selected
“right.” The official annotation supplies the ordered direction and
the full reverse uses a synthetic inverse. This native video-language
readout missed vertical direction on these two source clips. It used
eight samples and six response options. The earlier classifier
comparison used 16 samples and a dedicated two-label readout.
[Earlier action classifier and pixel control](../../../X-29/video-control/direction-result.md)

## Resource use and scope

The 102 requests took **76.42 seconds** through the bounded GPU worker.
The sandbox took 53.21 seconds including model startup and delivered
the result with one resident FP16 model and batch size one. Device
memory attributable to the worker peaked at **1.00 GB** under the
3.76 GB limit and returned to zero. The execution receipt binds the
weights, source revision, runtime, exact frame order, neutral timestamp
slots and token counts. Independent scoring reproduced the choices and
interval decisions for all 12 visual case-arm rows.

This development cohort was selected for geometric feasibility and
contains three videos. The answer interface constrains the next
token to a response letter or abstention. The experiment evaluates
that readout and quarter locator on this panel. The model's training
lineage includes upstream material from NExT-QA. Exact exposure
to the tested videos and prompts is unresolved. The findings leave
clip-level transfer to creator videos untested.

The results support testing a concrete observation before asking an
answer model to use it. A later observer can represent a directly
visible movement or sequence with source-bound samples and an explicit
abstention when it lacks the distinguishing evidence. Further model
tests should use windows that independent observers can first verify
from the actual delivered frames. The current checkpoint and sampling
readout missed the advancement gate on both answer and citation.

FabricO11y entries **2127–2137** bind the preparation, inference,
score, diagnostic and reproducibility stages. The aggregate retains
the binding hashes for the source media custody and sealed reviews.
[Machine-readable result](result.json)

The next development trial used released Perception Test object tracks to
evaluate one visible event, with a marked object and an explicit interval.
Sequential tracking yielded two grounded source pairs out of 18 and
missed its advancement threshold. [Object motion and citation result](../object-motion/result.md)
