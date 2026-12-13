# Trace-only review hit a candidate coverage limit

On 24 new CleanUp World navigation instructions, the trace-only
reviewer matched 18 published rules. A reviewer given the same
instruction and both formulas also matched 18. Native retrieval
matched 17 and the marked proposer matched nine. The trace-only
policy gained three paired cases and lost two against native
retrieval. It gained one and lost one against formula-only review.
The result fell short of the registered selection threshold.
[Protocol](cleanup-arbitration-protocol.md)

| Policy or proposer | Correct | Wrong and admitted | Held or rejected |
| --- | ---: | ---: | ---: |
| Marked Luna Low | 9 | 4 | 11 |
| Native retrieval | 17 | 7 | 0 |
| Accept only equivalent proposals | 6 | 0 | 18 |
| Formula-only review | 18 | 5 | 1 |
| Trace-only review | 18 | 5 | 1 |

## Coverage and order cues

Both policies used the same shared path on 17 cases. Six had
equivalent proposals and 11 had one admitted proposal. Seven
cases had separating histories and triggered one call per review
arm. Each review arm selected the published rule in four of those
seven cases. There were six disagreements with exactly one correct
proposal and one in which both proposals differed from the source.
The independent grader verified every displayed difference and
scored full temporal equivalence to the source.

Four disagreements allowed a pair of histories with identical room
counts, first and last states and loop entry. Each proposal approved
a different order. Trace-only review matched the published rule on
all four. Formula-only review matched three. A fixed first-mentioned
room heuristic matched two and returned a choice on every pair.
This four-case result separates the observed decisions from that
particular shortcut. Other cues and broader temporal reasoning
remain open.

## Candidate headroom and notation

With the source answers in hand, a perfect selector could have
matched at most 20 of the 24 cases using the admitted proposals.
The registered threshold required at least 21 against the native
baseline of 17. A better selector on these same proposals could
therefore gain at most three. Improving candidate coverage is
necessary before testing that larger gain again.

Seven marked proposals explicitly held and four failed the prefix
grammar. A separate post-grade diagnostic lowered one infix
Boolean operator between two fully parseable prefix operands.
This repaired three of the four rejects, and all three repaired
formulas matched the published rules. Native retrieval already
matched those same cases, so the diagnostic left the portfolio
ceiling at 20. This distinguishes a recoverable interface error from
an improvement to the answers available to the coordinator.

## Scope and runtime

The frozen native proposer used 400 separate labelled development
instructions. The study used 24 marked proposal calls and 14
review calls, all delivered. The two hosted stages took 57.20 and
33.71 seconds. Native proposal admission and contrast construction
took 2.07 seconds on one host core. The review calls saw the same
source command within each pair. The trace view kept proposals and
predicted truth bits hidden. Review measured published-label
agreement over four Boolean room predicates. A physical robot,
movement reachability and the speaker's intent would require other
evidence.

FabricO11y records 2321–2329 bind the enrollment, hosted calls,
contrast forms, independent preflight and grading, and notation
diagnostic.
[Prior transfer](cleanup-transfer-result.md) · [Machine-readable evidence](cleanup-arbitration-result.json)
