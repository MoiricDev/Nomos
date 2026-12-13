# Two warehouse histories missed thousands of rule changes

Across the 976 published warehouse rules, **838** had at least one
changed rule that passed both published histories and disagreed on
another history of four states or fewer. The native Rust checker and
the independent scorer agreed on all 19,082 changes, including each
shortest witness and its search rank. The original rules reproduced
all 1,952 published labels. [VLTL-Bench warehouse study](https://arxiv.org/abs/2507.00877) · [Protocol](census-protocol.md)

| Change | Cases | Different behavior within four states | Different behavior missed by both histories | Exposed by reusing observed transitions |
| --- | ---: | ---: | ---: | ---: |
| Unary operator | 6,447 | 6,447 | 1,460 | 306 |
| Binary operator | 2,892 | 2,870 | 695 | 91 |
| Action-role swap | 659 | 299 | 117 | 0 |
| Other published template | 9,084 | 9,035 | 2,046 | 319 |
| Total | 19,082 | 18,651 | 4,318 | 716 |

The two published histories missed 23.2% of the changes with a
distinguishing witness. Recombining their recorded transitions exposed
716 of those 4,318 misses (16.6%), covering 507 source rules. In this
bounded comparison no action-role swap that slipped past the original
pair acquired a witness from its observed graph. The graph can combine
steps that were recorded separately. Whether the warehouse can actually
execute the new history remains open.

For example, one published rule requires waiting on two consecutive
steps. Its positive history is `wait → no wait → wait`, after which
the last state repeats. Its negative history is
`wait → no wait → no wait → no wait`. Replacing the conjunction with
“until” preserves both labels. Reusing observed transitions gives a
four-step witness `wait → no wait → wait → no wait`. The original rule
rejects that sequence and the changed rule accepts it. The observed
graph admits the sequence by combining edges from the examples.

Violet can search for a distinguishing history before running an
expensive solver or reviewer. For an action decision, replay the
witness against an executable world model before it can justify a
commit. When only example histories are available, record agreement
on those histories and keep unsupported semantic differences open.
A finding of agreement through four states also leaves longer or
differently repeating histories unresolved.

This is a census of constructed alternatives on a fixed release.
Cases within a rule are related, and a replacement shared by two
families is counted in each. The percentages describe these cases.
The study measures trace discrimination with fixed canonical action
grounding; it leaves natural-language translator error rates open.

One CPU core took 2.12 seconds for projection, compilation, six tests
and two byte-identical evaluations. The independent scorer rederived
the trace projection and mutation roster and took 10.61 seconds. Both
worker records are query-visible in FabricO11y as 2266 and 2267.
[Machine-readable evidence](census-result.json)

An executable follow-up tests reachable counterexamples in a separate
published environment. [Taxi witness replay](taxi-result.md)

A later warehouse study measures the same example-pair limitation on
model-produced formulas and checks a discrepancy in source wording.
[Warehouse rule translation](lifted-result.md)
