# Native rules and model review of Unicode boundaries

Qwen2.5-1.5B-Instruct returned no executable rule expressions in
14 open-response requests. This exposed a failure at the boundary
between the language model and the native evaluator. A second screen
gave the same checkpoint a typed choice of executable patterns.
The two screens have different response and search constraints.
[Protocol](model-protocol.md) · [Qualified Unicode reference](result.md)

## Open-response screen

All 14 model drafts began with explanatory prose. Twelve reached
the 64-token cap. The native syntax gate held all 14 drafts before
they could affect a boundary. The two review routes returned 34
responses across the native drafts and seeded controls. Twenty-nine
reached the cap. One response fit the declared schema. It requested
a profile on the stale-rule control, which specified the extended
profile. The reviewers produced zero independently supported
catches, and both held the equivalent control due to invalid output.
The intended natural-error comparison had zero executable drafts.

The direct native comparison accepted the equivalent rewrite, found
the stale rule wrong at ten release offsets, and held the deliberately
underspecified profile. Its baseline matched the registry's literal
labels on all 1,351 interior offsets. The six-core FP32 workers took
227.87 seconds for the first translations and 551.10 seconds for
review. These are end-to-end worker measurements for the frozen
request and output budgets.

## Typed selection and review

The typed interface produced an executable choice for every rule.
Five agreed with the authority at all 1,351 interior offsets. The
other nine differed somewhere on that domain. There were four
distinct executable options per rule, including one consistent
with the authority. This measures selection among known rules.

| Decision route | Correct rules committed | Wrong rules committed | Correct rules held | Wrong rules with supported model witnesses |
| --- | ---: | ---: | ---: | ---: |
| Single typed choice | 5 | 9 | 0 | — |
| Self-review | 2 | 3 | 3 | 1 |
| Independent review | 4 | 4 | 1 | 1 |
| Direct native check | 5 | 0 | 0 | — |

A supported witness requires a submitted bit that agrees with the
native label and differs from the draft at the same point. Other
holds include unsupported labels and uncertainty. Independent
review retained two additional correct rules, allowed one additional
wrong rule and tied on supported catches. The advancement gate
failed. Both reviewers caught the stale control when shown two
targeted points. Both falsely held the equivalent rule and committed
despite the unresolved profile. The direct native route handled these
controls using executable equivalence and explicit profile scope.

The typed choice worker took 77.38 seconds including the failed
handoff to review. A path correction resumed from the same sealed
14 choices. The 68 fixed-point label requests then took 248.95
seconds in the bounded worker. Each isolated native replacement
check covered 1,351 offsets in a median of 4.68 ms, including
sandbox launch. The native route has the encoded authoritative rules.
The model routes infer behavior from the source and their inputs.

## Change the experiment's point selection

The two fixed points could expose only **one of nine** wrong rules,
even with perfect labeling. The preregistered requirement of two
additional supported catches was therefore unreachable. Both model
routes caught that same reachable error.

A separate exact Rust audit ranked points using only disagreement
among the four offered patterns. It chose the pair separating the
most pattern pairs. Seven rule groups separated all six possible
pairs and seven separated five. The independent grader then checked
the originally selected model drafts at these newly chosen points.

| Two-point policy | Wrong drafts with a distinguishing point |
| --- | ---: |
| Initial fixed shortlist | 1/9 |
| Ranked by exact pattern disagreement | 8/9 |

All five correct drafts remained consistent at the ranked points.
Selecting the new points took 1.67 seconds in the one-core worker,
including two Rust builds and 56 exact option projections. The
coverage audit used the sealed draft behavior to measure what
the two points exposed.

## Observed review on ranked points

Both reviews reran on the original drafts and the new point passages.
Independent scoring verified that 56 native requests changed only
their point passages. The 12 seeded requests retained the same bytes
and produced identical labels and logits.

| Reviewer | Supported catches at fixed points | Supported catches at ranked points | Correct drafts held at ranked points | Wrong drafts committed at ranked points |
| --- | ---: | ---: | ---: | ---: |
| Self-review | 1 | 2 | 4 of 5 | 4 of 9 |
| Independent review | 1 | 6 | 5 of 5 | 0 of 9 |

Ranking made eight of the nine wrong drafts detectable. The
independent reviewer caught six of those eight, including four
that self-review missed. It held every native draft. The same two
seeded controls still failed. Both model routes falsely held the
equivalent rule and committed on the unresolved profile. Each
continued to catch the seeded stale rule. The advancement gate
remains false. Validate each proposed counterexample with the
authority before it can veto a commitment. A witness-seeking
check alone is poorly calibrated as the commitment policy in this
configuration.

The rerun used the same six-core CPU and the same FP32 Qwen snapshot.
The 68 typed requests and decision sealing took 244.15 seconds.
This is development evidence on the same public cohort. Ranking was
introduced after observing the original point coverage limit.

For an executable source use its native semantics directly. Where
interpretation is needed, let a learned module propose constrained
candidates and let the native evaluator select boundaries that can
separate them. Authority determines the expected label and the
profile. Keep unresolved scope explicit in the handoff.

The independent score and exact replay cover both model screens.
Recompiling and replaying all 34 model and control plans preserved
the predictions or syntax rejections. The build artifact was retired.
[Machine-readable results](model-result.json)
