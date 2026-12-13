# CleanUp World exposed complementary translator errors

Violet's room markings fell short of the registered transfer gate.
On 24 held navigation instructions, the marked model matched 13
published rules, the same model with the original instruction matched
11, and native retrieval matched 13. The marked model gained four
pairs and lost two against unmarked Luna Low. It gained eight and
lost eight against native retrieval. The one-sided paired results
were `p = 0.34375` and `p = 0.59819` respectively. The protocol
required a net gain of at least four with `p <= 0.10` over each.
[Registered comparison](cleanup-transfer-protocol.md)

| Exact source-label agreement | Cases | Luna Low | Marked Luna Low | Native retrieval |
| --- | ---: | ---: | ---: | ---: |
| Single visit | 6 | 4 | 5 | 1 |
| Sequential visit | 6 | 3 | 5 | 4 |
| Avoidance | 6 | 1 | 1 | 4 |
| Alternative route | 6 | 3 | 2 | 4 |
| **Total** | **24** | **11** | **13** | **13** |

Native retrieval used 424 disjoint labelled development utterances.
The model arms received a shared room vocabulary, formula grammar
and two grammar examples. Both made one call per original
instruction. The marked arm also saw the original text with exact
color words bracketed. All 48 hosted calls delivered. The grammar gate
admitted 19 unmarked model drafts, 18 marked drafts and all 24 native
drafts. The unmarked model issued one hold and four invalid formulas.
The marked model issued four holds and two invalid formulas.

The published hard-labelled files contained 857 aligned rows.
Deduplication and removal of one conflicting instruction left 448
navigation and 143 manipulation utterances. The test selected six
navigation instructions per family. This preserves a published
four-room vocabulary while keeping raw manipulation targets with an
unverified atom mapping outside the comparison. The primary endpoint
is fidelity to the published formulas. The original data and later
cleanup pipeline document annotation revision and ambiguous records.
[Source intake](cleanup-source.md) ·
[Published cleanup pipeline](https://github.com/h2r/Lang2LTL/blob/13df1ae71432b92432c4896ded17467e9f6b1f7a/README.md#grounded-dataset-cleanup-world)

## Agreement and room constraints

All 24 admitted mismatches produced a concrete separating history
under complete temporal equivalence and independent replay. Applying
an additional constraint that at most one room can be occupied at
any step left every score unchanged. Physical adjacency and
simulator execution were outside this check.
[Spot equivalence method](https://spot.lre.epita.fr/tut04.html)

The marked model and native retrieval solved different cases. Their
sets of correct drafts cover 21 of 24 instructions together, with
five correct on both. This is coverage available to a selector that
already knows the reference. A label-blind rule that accepted only
when these two systems proposed equivalent formulas accepted five
cases, all correct, and held 19. Accepting when any two of all three
systems agreed accepted 15, including four wrong rules. Agreement
between the two Luna prompts accepted 12, including three wrong
rules. These are post-grade operating points on the same 24 cases.

Native retrieval provides a useful independent proposer on this
dataset. The family counts and uncovered errors justify testing a
route that uses input evidence to choose or verify proposals. They
leave the performance of such a route open. Keep the exact verifier
and source ambiguity separate from proposer agreement.

## Cost and provenance

The bounded worker took 119.93 seconds for all hosted calls, 1.60
seconds for preparation, compilation and native retrieval replay,
and 1.32 seconds for the common grammar-gate replay. The preparations
and gate consumed one host core and no GPU. FabricO11y records
2313–2319 bind the enrollment, calls, gate and independent checks.
[Machine-readable evidence](cleanup-transfer-result.json)

The subsequent fresh comparison tested whether a coordinator could
select between native and marked proposals from the command and
concrete histories. [Arbitration results](cleanup-arbitration-result.md)
