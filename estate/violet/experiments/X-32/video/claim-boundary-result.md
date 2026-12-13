# Why the X-32 video claims failed

The original X-32 local comparison admitted **zero of 11** video
claims. Replaying all 11 sealed verifier decisions separated missing
evidence from format, type, and claim disagreement. An independent
source review also checked what the proposer could read. [Original results](../result.md)

| Verifier reason | Proposals |
| --- | ---: |
| No eligible native report | 1 |
| Malformed model output | 1 |
| Malformed typed claim | 3 |
| Invalid claim type or value | 2 |
| Disagreement with the independently authored card | 4 |

The eligible native report text expressed the complete reference
relation in three cases. One of those bundles also contradicted
itself. Seven were partial or ambiguous, and one had no eligible
report. All nine parsed proposals contained a material error.
The reviewer found zero rejections attributable solely to spelling
or normalization. This is a single independent semantic review of
the eleven historical inputs.

## Two checks serve different purposes

Holding a synthetic typed claim and its trusted card fixed, the
original Rust verifier passed the claim with a supporting report,
an unrelated same-time report, and a contradictory same-time report.
It rejected a disjoint interval, a removed condition, and a wrong
unit. This establishes exactly what the receipt verifies. It can
certify a typed match to a trusted card in the presence of a timely
report. Semantic support from the report remains an independent
question.

Violet should track **typed match**, **citation identity and exact
text**, and **evidence support for the complete claim** separately.
The archived checked and flat runs therefore establish how that
workflow handled rejected proposals. Claims about downstream
improvement still require accepted claims on fresh cases.

The signed replay is Fabric011y row 2372. The compact record binds
the six original run archives, verifier implementation, and semantic
review. [Aggregate evidence](claim-boundary-result.json)

## Speech-only preparation

The follow-up needed more eligible audio from the pinned Collatz
edition. Running the existing SONAR checkpoints over 180 seconds
produced 18 ten-second speech reports and added 12 new reports. The
six overlapping reports matched both their archived audio hashes and
decoded text exactly. The four-core worker took 179.03 seconds
and peaked at 10.24 GB. The signed observation is Fabric011y row
2373. Waveforms and intermediate embeddings were temporary.
[Paired extraction protocol](claim-sources-protocol.md) ·
[Held extraction result](claim-sources-result.md)
