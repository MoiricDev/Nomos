# NExT-GQA temporal evidence intake

The published benchmark pairs visual multiple-choice questions with one
or more original supporting time intervals. Its native grounded score
requires a correct answer and temporal intersection over the submitted
window of at least 0.5. The release scorer takes the maximum separately
for intersection-over-prediction and intersection-over-union across
annotated segments. It can skip unanswered or missing submissions in
its grounding averages. Violet records full-denominator coverage and
separately checks whether each cited report actually entails the answer.
[CVPR paper](https://openaccess.thecvf.com/content/CVPR2024/papers/Xiao_Can_I_Trust_Your_Answer_Visually_Grounded_Video_Question_Answering_CVPR_2024_paper.pdf) · [Pinned official annotations and evaluator](https://github.com/doc-doc/NExT-GQA/tree/63772e0256ad9e34b83d6a108f1ba2041b924607)

An independent intake joined all 3,358 validation and 5,553 test questions
by video and question identifiers. The 567 validation videos and 990
test videos are disjoint. The diagnostic excludes a question with any
nonpositive or out-of-duration interval or a nonunique correct choice.
Three validation questions have overlong intervals. Thirty-six test
questions have negative starts, and one has duplicate correct option
strings. This strict diagnostic keeps the other 3,355 validation and
5,516 test questions. It reports those exclusions rather than repairing
author labels.

| Video-blind window | Validation IoP / IoU ≥ 0.5 | Test IoP / IoU ≥ 0.5 |
| --- | ---: | ---: |
| Whole video | 356 / 356 | 473 / 473 |
| Middle half-second | 886 / 1 | 1,324 / 1 |

The same midpoint window applied to every question in each video. It
met the native overlap rule on 24.0% of eligible test questions and met
the union-normalized rule on one. This is evidence about the temporal
scorer and its blind-control floor. It establishes no answer correctness,
report sufficiency, or video comprehension.
[Exact blind control counts](nextgqa-span-controls.json)

A label-blind validation nomination selected VidOR item
`1160/6413546609`. The local audiovisual file matched the pinned mirror
object digest and reported 29.97 video frames per second. Its container
duration was 47.253 seconds. The independently joined benchmark declares
a 47-second clock. The intake projected two complete half-open windows
at 0–30 and 30–47 seconds without rewriting the source. Two separate
private projections bind the four eligible questions and scorer entries.
The fifth question is excluded by the interval policy. This single clip
qualifies a development path and provides no held-source score. The
mirror digest identifies the tested bytes. Original-source byte parity
and individual attribution are separate provenance fields.
[Original VidOR source description](https://xdshang.github.io/docs/vidor.html)

The bounded observation worker returned five speech reports and two
vision reports. On the four admitted questions, the independent timing
audit found one case with any report meeting the 0.5 IoP threshold and
one meeting the 0.5 IoU threshold. Both came from the speech interval
set. The vision report intervals reached zero on both measures.
A geometry-only five-second tiling also reached one question at each
threshold. These are upper bounds for the measured packet times, before
semantic report review.

The one-clip answer adapter requests one original option letter or null.
It permits at most one citation from the exact delivered reports. It
compares full reports with question-only inputs for all four frozen cases
at the same 1,500-token input and 48-token output ceilings. Native
localization and answer correctness use the original exact choice index
and half-open interval overlaps. Missing, invalid and abstained
predictions remain in the denominator. This development check does not
evaluate held-film transfer or source entailment.

## One-clip result

| Input | Strict answer correct | Admitted citation | Native grounded answer | Answer-only diagnostic |
| --- | ---: | ---: | ---: | ---: |
| Question only | 2 / 4 | 0 / 4 | 0 / 4 | 2 / 4 |
| Question and reports | 0 / 4 | 1 / 4 | 0 / 4 | 1 / 4 |

The only admitted citation met neither temporal overlap threshold.
An independent replay reconstructed all eight requests and reproduced
the strict score. Two rejected responses used unique exact option
text, and three responses supplied answer letters along with invalid
citation field types. A post-run answer-only projection used only
the visible option list and the frozen response. It recovered a
choice for all eight submissions. The projection was sealed before
checking correctness. The strict results and citation decisions
stay as originally scored.

Separating answer decoding from citation admission recovers one
correct report-assisted answer in this diagnostic. The current
report intervals still offer insufficient coverage for an informative
grounding comparison on the whole clip. A future comparison should
freeze typed choice and cited-interval contracts and audit whether the
observation intervals can express the annotated evidence before
enrolling disjoint videos. One clip gives no reliable estimate of
the effect of supplying reports.

The observation, strict predictions, and score have Fabric011y
entries 2097–2099. Entries 2102–2103 bind the answer transport
diagnostic. [Machine-readable development result](nextgqa-pilot-result.json)

## Validation timing coverage

An annotation-only audit compared eleven question-blind schedules on
the 3,355 eligible validation questions. Windows start at zero, repeat
at the stated stride, and clip to the declared duration. A question
counts if any one window in the schedule reaches 0.5 against any
published supporting interval. The two columns allow different
winning windows. These are upper bounds assuming perfect selection
from the schedule. No model generated reports from these windows.

| Window schedule | Total windows across 567 videos | Possible IoP ≥ 0.5 | Possible IoU ≥ 0.5 |
| --- | ---: | ---: | ---: |
| 30-second grid | 1,042 | 607 (18.1%) | 498 (14.8%) |
| 1-second grid | 24,038 | 3,345 (99.7%) | 388 (11.6%) |
| 4-second grid | 6,224 | 2,902 (86.5%) | 1,705 (50.8%) |
| 4- and 16-second grids together | 7,847 | 2,902 (86.5%) | 2,306 (68.7%) |

Adding 16-second windows to the 4-second grid covered 601 additional
questions on IoU for 1,623 extra windows. The native IoP count stayed
the same. This supports testing a two-scale schedule under a measured
observation budget. The one-second schedule nearly saturates the
native temporal upper bound while offering low coverage on the more
length-sensitive IoU check. A uniformly chosen one-second window
would be expected to pass IoP on about 776 questions and IoU on about
17. This selection control uses no question, image, or answer.

The audit used only the official validation tables. Its Fabric011y
entry is 2104. The validation timing result only compares candidate
intervals. Reports, actual selections, runtime of media inference,
answer correctness, and source entailment require separate checks.
[Complete timing schedule measurements](nextgqa-window-result.json)

## Matched observation preparation

One bounded decode produced 376 source frames and 17 four-panel
contacts covering the 47-second validation clip. The two coarse
contacts matched the original coarse projection byte for byte. The
other 15 contacts use the 4- and 16-second schedule. The projection
took 1.47 seconds and emitted 3,668,057 bytes of image data.

Independent interval replay found a possible native timing match
for one of four questions using the multiscale visual contacts and
zero using the coarse visual contacts. The question with a matching
multiscale visual interval also has a matching interval from the
shared speech reports. Each combined packet can therefore cover the
same single question on timing alone. This source can still
distinguish visual evidence recovery and response transport from a
change in the combined packet's timing coverage.

The preparation manifest and source are bound to Fabric011y entry
2105. [Matched observation and scoring protocol](nextgqa-temporal-protocol.md)

## Matched observation and answer result

SmolVLM-256M-Instruct delivered all 17 image reports over five CPU
groups. The run took 499.90 seconds end to end and reached 4.10 GB
of peak host memory. The coarse and multiscale arms each included
the same five pinned speech reports. Qwen2.5-1.5B-Instruct received
only the selected report packet and published question/choices.

| Input | Decoded answer selections | Answer correct | Admitted citations | Correct and localized |
| --- | ---: | ---: | ---: | ---: |
| Question only | 1 / 4 | 1 / 4 | 0 / 4 | 0 / 4 |
| Coarse windows with shared speech | 0 / 4 | 0 / 4 | 0 / 4 | 0 / 4 |
| 4- and 16-second windows with shared speech | 4 / 4 | 2 / 4 | 0 / 4 | 0 / 4 |

All 12 answer replies decoded as a choice or an explicit abstention.
The four multiscale citation calls returned two abstentions and two
invalid replies. Both invalid replies were answer-choice letters.
The locator had been asked for a report identifier. Citation status
did not erase any decoded choice.
The four coarse replies abstained before citation selection.

An independent reviewer assessed the full contents of both report
packets before studying the selected answers. Neither packet
contained a single report sufficient to distinguish the correct
choice from the alternatives for any of the four questions.
Consequently neither packet could support the one-report grounding
contract in this clip, even with perfect report selection. This
diagnoses a gap in the emitted descriptions. The investigation
made no source-level finding about information omitted from the
reports or joint support across multiple reports.

The two answer and citation worker stages are linked to Fabric011y
entries 2110–2111. The CPU observations and report attachment are
entries 2108–2109. A larger matched test of temporal grounding
should first qualify question-directed observations against the
generic reports and a native pixel or clip control. Freeze what
distinguishes a sufficient report, and compare it at a common
observation budget before enrolling held videos.

### Matched CPU and GPU observation

The first GPU attempt cleared the hardware checks and stopped before
inference on a Python mount fingerprint mismatch. An independent
virtual replay isolated 11 generated bytecode files and two
directories that become empty when those files are removed. Retiring
those files reproduced the full reviewed runtime profile, including
the original Python tree fingerprint. The hardware gate remained
in force.

The recovered GPU route delivered all 17 reports in **107.71
seconds**, versus **499.90 seconds** for the CPU route. All 17
report texts matched exactly. The observation-only wall-time ratio
was **4.64×**, with the five GPU groups including cold and warm
inference passes. The GPU worker reached 3.53 GB of device memory
under its 3.76 GB hard limit and returned to zero attributable device
memory at exit. Projection, answer inference, and runtime recovery
are separately timed. The primary answer experiment used the
CPU-generated packet.

Fabric011y entries 2106–2107 bind the initial refusal and diagnosis.
Entries 2112–2114 bind runtime recovery, the successful GPU retry,
and the parity comparison.
[Machine-readable temporal result](nextgqa-temporal-result.json)

The follow-up compared generic reports, directed reports,
and direct pixel choices on two different validation clips.
It also measured how explicit frame-panel timing could
change the evidence the same images can express.
[Directed observation result](nextgqa-directed-result.md)

A subsequent native video run held the frames fixed and reversed their
interior order. Under independent review, only two of six timing-eligible
quarters visibly supported their keyed choice. Same-frame order changed
all 48 paired logit vectors. Each arm produced zero correct localized
answers, and an oracle selecting the geometry-qualified quarter could
recover one answer in each visual arm.
[Native motion comparison](motion-observer/result.md)

Independent annotation join SHA-256
`a1d86574771f1cb6c20da26190276882982bc176454b904558ae7a09f2bb0153`.
Independent span controls SHA-256
`9d77eec9e2950011eb0e71047f4d31e2b743d19a321a5aa58dcc4cce3548c44c`.
Independent temporal headroom SHA-256
`51419d53c90a7187bd4e78bb9698308f7880320d49e9be6cba6d62a77b6483c5`.
