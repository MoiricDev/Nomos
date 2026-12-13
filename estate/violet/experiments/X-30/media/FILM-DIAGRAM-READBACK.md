# Diagram readback on three complete creator films

Violet reran 69 typed prompts from the complete 3Blue1Brown, Kurzgesagt,
and Veritasium film archive. It paired each with a prompt that kept the
same question cutoff and reports and appended a visual reading of the
same proposed claims. The denominator covers 60 primary questions,
including 24 transfer questions, and nine separate control cases.
Each arm used the same frozen text checkpoint and answer ceiling.
[Registered protocol](FILM-DIAGRAM-PROTOCOL.md) · [Source films](../disposition.md#full-creator-films)

| Film | Primary exact answers, typed | Primary exact answers, diagram |
| --- | ---: | ---: |
| 3Blue1Brown | 5/20 | 6/20 |
| Kurzgesagt | 7/20 | 6/20 |
| Veritasium | 3/20 | 2/20 |
| Total | 15/60 | 14/60 |

Every one of the 138 response packets contained eligible timecoded
reports. The raw response JSON for every packet contained an empty
citation array. The independent reviewer reproduced the exact-answer
counts and found no answer with a citation that localized its evidence.
Every entailment queue was empty for that reason. Neither arm produced
a grounded answer on this panel. This directly identifies citation
omission in the model response rather than removal by the parser.
The signed aggregate found 0/24 grounded transfers for each new arm.
The archived flat speech-and-vision arm had 1/24. The diagram route
missed the registered promotion gate. The aggregate scoring receipt is
query-visible at FabricO11y journal position 2093. [Signed result](film-diagram-result.json)

## Was there a usable citation in the input?

The independent reviewer examined all 16 distinct primary questions that at
least one of the two arms answered exactly. The arms share the same retained
reports for each question. Nine questions had a set of timecoded reports
that entailed the answer and satisfied the original temporal-localization
rule. Five had reports in the required interval whose content was
insufficient. Two had no temporally eligible retained report.

On nine questions, the model had a usable citation selection available and
emitted none. On seven, the retained reports could not support the answer
under the same rule. This retrospective assessment establishes citation
headroom. The original scores use the citations the models actually
returned. Independent retained-report assessment SHA-256
`12faaa28b077653a64d5859da0eb545f0a0505d406348b7e3d14b5eac33ebfbe`.

## Reproducibility and cost

All 222 candidate artifacts matched their supplied SHA-256 values.
All 69 fresh typed rows matched the corresponding original rows in every
field, including raw response and input tokens. The diagram readbacks
added a median of 37, 50, and 36 input tokens on the three films,
respectively.

The 69 visual requests had 37 distinct image-and-instruction pairs when
grouped within each film. Replaying one delivered response per group
reconstructed all 69 downstream prompts exactly in this archived run.
This identifies 32 duplicate visual requests in these conditions. It
does not measure a runtime speedup or transfer to a different vision model.
The candidate worker receipts are query-visible in FabricO11y at
journal positions 2088, 2089, and 2090.
[Exact replay receipts](film-diagram-candidate-replay.json)

Independent review receipt SHA-256
`261dd6272d563b10b2bc3c7b463536744838dde6de65e6ad0efe393c8d96a32e`.

## Separate citation selection

A retrospective diagnostic held each answer fixed and proposed one
citation from its retained timecoded reports using BM25. One selector
searched with the question. The second added the fixed answer words.
The candidate stage froze both proposals for all 138 responses before
independent scoring. Credit required an exact answer and a report that
was admissible, time-localized, independently sufficient, and supported
by the original film.

| Search text | Grounded primary responses | Grounded controls |
| --- | ---: | ---: |
| Question | 13/120 | 0/18 |
| Question and fixed answer | 14/120 | 0/18 |

The second selector gained one paired response and lost zero. The two
original answer arms contribute 60 primary responses each. This
diagnostic demonstrates citation recovery on the archived panel. A
confirmation study needs fresh sources and measures false support and
abstention as well as recovered citations.

Frozen proposal manifest SHA-256
`0f99745791be3dc9362535cb48828461db15644f67292469c0fa5a910d6c9106`.
Independent retrospective assessment SHA-256
`897733c785ab47147a6708296a3641d376065143c85963aea15c4be66ff56841`.
