# Can frame order help answer and cite a video question?

The earlier directed still-image reports supplied no independently
sufficient answer evidence on six development questions. A separate
same-frame experiment established sensitivity to motion direction in a
two-label V-JEPA 2 readout, nearly reproduced by a cheap pixel matcher.
This trial asks if motion order helps a video-language observer answer
a more varied question and point to its supporting interval.
[Directed still-image result](../nextgqa-directed-result.md) · [Motion direction result](../../../X-29/video-control/direction-result.md)

## Frozen development cohort

Enroll three fresh NExT-GQA validation videos and two temporal questions
per video using the recorded hash order. Exclude all three earlier
development videos. Eligible benchmark types are TN, TC and TP. Each
source has a 32 to 58 second benchmark clock covered by the decoded
video stream. Each item has one exact matching keyed choice, valid
published supporting intervals, and at least one equal quarter reaching
both 0.5 temporal overlap thresholds against the same annotated span.
Select with this geometric eligibility rule before inference. This
deliberately enriches the development panel for cases that the citation
contract can express. The model receives all four quarters and no
per-question evidence eligibility labels.

Use half-open intervals in integer milliseconds and eight distinct
equally spaced sample times per quarter, rounded to the nearest time
available from the common 8 Hz decode grid. The frame budget is 96
samples across 12 quarters. Compare chronological frames with the same
first and last frames and the six interior frames reversed. Pass the
same slot timestamps, visual shape, options and prompts to both arms.
Keep source times and the ground-truth key outside inference. Spoken
audio is outside this visual diagnostic. Include a question-only
control using the same model and options.

## Inference and decision

Run the pinned SmolVLM2 256M video checkpoint through its video
processor using explicit RGB buffers and no automatic frame resampling.
Process one request for an answer and a separate request assessing
whether the quarter contains visible evidence. Use the same number of
requests for each visual arm and one next-token decision per request.
Allow letters A through E or abstention F for an answer and A or B for
the evidence judgment. Keep all legal logits. For each question choose
the quarter with maximal yes-minus-no evidence margin. Ties select the
earlier quarter. This location is chosen even when the margin is
negative or the later answer abstains. Read the answer from that same
quarter. A tie at maximum answer logit is an abstention. The answer
and choice-independent locator prompts are fixed before the run.
Record startup, elapsed processing, outcome and resource use. Use a
single qualified GPU worker under its existing device-memory ceiling
and bound candidate execution to 700 seconds.

Run a separate feasibility probe on two retained SSv2 direction clips,
one from each original direction. Check each ordered response against
its official action direction and its fully reversed response against
the synthetic inverse. Record any out-of-scope answer separately.
This probe verifies input, output and direction behavior and supplies
no new estimate on fresh videos. A correctness claim about physically
interpreting an order intervention needs both directions correct in
each pair. Reversal of the six interior frames on NExT-GQA keeps the
original question for the matched comparison. The permuted video carries
no new official action or answer label.

## Scoring and stopping

Seal predictions and source-address mapping before opening keys. For
each of the six cases count answer correctness and localization
regardless of choice, plus the joint scores. The official native
grounded definition uses an exact answer and intersection-over-prediction
of at least 0.5. Also report intersection-over-union at 0.5 and require
both, and independently sufficient visible evidence, for the stricter
joint score. Keep all cases in the denominator, including abstentions
and failures. The independent reviewer sees only the cited eight frames
in presented order, the question and the options. With the arm, model
choice and key withheld, ask for the answer and its distinguishing
visible observation or an explicit abstention. The reviewer cannot use
the surrounding source to recover missing evidence.

Advance this approach only for at least two net paired gains in correct
choices and two net paired gains in the stricter grounded score, with
grounded gains on at least two source videos. Report ordered versus
permuted in aggregate and by case, independent answer evidence and
resource cost separately. This screen supplies a development decision.
The model authors report caption training using LLaVA-Video-178K, which
releases NExT-QA-origin material. Exposure to the exact videos,
questions or intervals is unresolved. No training-disjoint claim can
follow from the paired comparison.
[Model release](https://huggingface.co/HuggingFaceTB/SmolVLM2-256M-Video-Instruct/tree/9cda5c165b28c68a52e9bb542d2b89f0f6963709) · [Training paper](https://arxiv.org/pdf/2504.05299#page=8) · [Upstream training data](https://huggingface.co/datasets/lmms-lab/LLaVA-Video-178K) · [Benchmark authors’ evaluator](https://github.com/doc-doc/NExT-GQA/blob/63772e0256ad9e34b83d6a108f1ba2041b924607/code/TempGQA/eval_ground.py#L27-L64)
