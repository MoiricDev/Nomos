# Matched energy and autoregressive trajectory ranking

Two 444-parameter recurrent rankers saw the same trajectories and
anonymous short probes on the public reservoir fixture. One computed
a probability over all complete continuations of up to three steps.
The other computed one next-step probability at a time. Both ranked
the same list of candidates. An independent simulator checked whether
each selected trajectory could actually occur.

| Ranker | Ordinary queries with matched impossible paths | All combined-rule queries |
| --- | ---: | ---: |
| One-edge fit | 3,175 / 7,567 | 4,427 / 23,328 |
| Variable-history fit | 6,272 / 7,567 | 4,953 / 23,328 |
| Hidden Markov model | 6,558 / 7,567 | 5,097 / 23,328 |
| Matched autoregressive ranker | 6,459 / 7,567 | 5,025 / 23,328 |
| Globally normalized energy ranker | 6,442 / 7,567 | 5,020 / 23,328 |
| Exact reference with the public mechanism library and probes | 7,133 / 7,567 | 5,875 / 23,328 |

The energy model trailed the HMM by 1.53 and 0.33 percentage points.
It differed from its matched autoregressive arm by 17 and 5 successful
selections, respectively. Neither panel cleared the prespecified
three-point gate for unseen-law confirmation. The immediate-law
subgroup favored energy over matched autoregression by 51 selections
on the ordinary matched panel. The other two ordinary law subgroups
favored autoregression. The subgroup pattern is descriptive.

The public library encodes the underlying transition shapes. Its
higher score establishes value for known dynamics in this task and
gives a reference for later learned systems. This single fixed-seed
test provides no comparison on independently authored unseen laws.

Three Rust checks passed: a complete-space normalization count,
an independent explicit three-step partition, and a finite-difference
gradient check for both objectives. The independent scorer verified
all four laws, both strata, all 38,448 input IDs, the shared
input-class mapping, and both compressed forecast hashes. The
single-core paired candidate worker took 13.12 seconds end to end,
including output delivery. The grade took 2.80 seconds. Fabric011y
entries 2100 and 2101 bind the predictions and score to source
revision `e45c8b99143e16871c627acd95647bf17d95ab34`.

[Registered protocol](neural-development.md) ·
[Fitted baselines and their information boundary](fitted-result.md) ·
[Machine-readable result](neural-result.json)
