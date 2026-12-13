# BM25 remained the reference for complete evidence selection

On 209 held SciFact claim–abstract pairs, ordinary BM25 retained an
entire annotated rationale on **166** pairs with a three-sentence
budget. The calibrated distinct-term selector retained a complete
rationale on **165**, and the contiguous-window selector on **142**.
The paired coverage-minus-BM25 effect was **−0.48 percentage
points**, with a 95% interval of **[−2.56, +1.51] points** across
164 claim–paper components. The advancement gate failed.
[Frozen protocol](evidence-selection-protocol.md) ·
[SciFact benchmark](https://aclanthology.org/2020.emnlp-main.609/)

| Complete annotated rationale | 1 sentence | 2 sentences | 3 sentences | 4 sentences |
| --- | ---: | ---: | ---: | ---: |
| BM25 | 98 | 140 | **166** | 178 |
| Distinct term coverage | 101 | 139 | 165 | 179 |
| Contiguous window | 98 | 125 | 142 | 154 |
| Rationale-length upper bound | 195 | 207 | 209 | 209 |

The two methods disagreed on five cases at three sentences.
Distinct coverage won two and lost three against BM25. It
recovered six of 14 cases whose every valid published alternative
required multiple sentences, compared with five for BM25. For
the 195 cases with at least one singleton rationale it recovered
159, compared with 161. The small multi-sentence stratum provides
limited evidence about truly distributed context. The two methods
used nearly the same byte budget, at 563.67 and 564.65 mean text
bytes per packet.

Independent audit reproduced every projection against the
publisher's archive. The study retained 367 calibration pairs
after excluding 197 overlapping candidates under the held-paper
and claim filters. Calibration selected a coefficient of 1.00
and named BM25 the stronger control. The held candidate saw only
claim text and the ordered sentences of the known source. The
held worker took 0.116 seconds including sandbox and host
orchestration. Fabric011y 2391 and 2392 bind independent
projection and grading evidence.

## Reused video claims

In a blinded replay of the 20 archived Luna proposals, 15
three-report selections supported the whole claim with each
method. This includes seven of nine native-speech cases and
eight of 11 caption cases. Twelve bundles contained at most
three reports, so all their reports fit. Among the eight longer
bundles, all captions, each method supported six claims. BM25
and distinct coverage selected identical report IDs in 18 of
20 cases. The paired review assessed 26 distinct passages across
the three methods.

For the seven original cited proposals, each selector's full
reports supported four. The original quotations used 607
total text bytes and the BM25 selections used 1,729. The previous
quotation review credited two. Treat this comparison as a context
budget diagnostic on reused claims. Fabric011y 2393 binds the
blinded selector comparison. [Original quotations and claims](claim-luna-result.md)

A post-hoc sensitivity used one fresh blinded reviewer for
both context sizes. The reviewer agreed with the primary
review on 25 of 26 shared packets. Full source bundles
supported **18/20** claims and the BM25 packets supported
**16/20** under this review. Full bundles recovered two claims
and lost none, with 6,187 total report bytes versus 5,093.
That is 21% more report text across the panel. On the seven
cited cases this same reviewer again credited four BM25
packets and two original quotations. Fabric011y 2395 binds
the sensitivity.

Keep the full eligible source bundle when it fits the context
budget on this workload. Use BM25 as the reference when
selection is required. The public study supplies the source
abstract and measures retrieval of annotated rationales. The
video pairing uses previously exposed claims and independently
judged support. Both leave automatic admission to a fresh
evaluation. [Aggregate results and pins](evidence-selection-result.json)
