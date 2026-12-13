# Question-directed observation on disjoint development clips

The preceding one-clip trial found no report that established a correct
answer. This development study tests whether asking for a specific kind
of visual evidence changes that result. Use two different official
NExT-GQA validation videos with three eligible native questions each.
Enrollment uses a fixed hash order, public metadata and media availability.
Keep the original test split and scorer key outside candidate execution.

Divide the published source clock into four half-open intervals of
approximately equal duration. Decode each video once. Sample each interval
at the same four relative positions and use the same chronological contact
sheet in each visual arm. The question-only control receives no visual
reports. All visual arms use the same SmolVLM checkpoint and 40 generated
tokens or an earlier end-of-sequence token per sheet. The two report arms
use the same capped text answer and citation model after observation.

| Arm | Input to the visual module | Per-question decision |
| --- | --- | --- |
| Generic reports | Four contact sheets with a generic observation request | Separate choice and report locator |
| Directed reports | Same sheets and the question, with options withheld | Same separate choice and report locator |
| Direct pixels | Same sheets, question and options | Unique modal visible choice across sheet replies, citing its earliest voting interval |
| Question only | No image call | Same choice model with an empty report packet |

Generic reports can be cached per video. The experiment allocates four
visual opportunities to each question within each visual arm. Realized
inference calls are eight generic, 24 directed and 24 direct, before
any backend parity replay. Report each arm's observation and follow-up
work explicitly. This comparison does not allocate equal total model
compute to the direct and report pipelines.

Seal the contact bytes and exact prompts before GPU admission.
Freeze all candidate choices and time citations before opening the key.
Grade all six questions per arm. Report correct choice, actual citation
coverage, the official intersection-over-prediction threshold of 0.5,
intersection-over-union at 0.5, and answer correctness jointly with
each metric. Also report an independent check of whether any single
emitted report could distinguish the keyed answer, and whether that
same report can meet the temporal criteria. The geometry-only ceiling
uses the same four intervals for all visual arms.

The decision is whether question direction opens a useful development
case for a larger grounding trial. Report missing outputs and ambiguous
or unsupported observations over the full roster. Analyze matched cases.
Useful signal requires at least one source with a semantically sufficient
and correctly timed directed observation that its generic counterpart
does not supply. A native direct-pixel comparison determines whether a
report layer has a prospective advantage for that case. The small
cohort provides conformance and failure analysis. A held evaluation
requires a separately frozen roster and decision gate.
