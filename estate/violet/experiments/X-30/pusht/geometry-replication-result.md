# Frozen geometry calibration gained overlap and missed the advancement gate

Violet carried the unchanged 12 coefficients from the earlier
pair-readout study into a prospective comparison on 128 fresh
starts. The candidate achieved 0.2736 mean terminal block IoU
against 0.2679 for fixed pixel geometry. The gain cleared the
0.005 point-estimate threshold, and its paired interval crossed
zero. The full advancement rule failed.
[Frozen protocol](geometry-replication-protocol.md) ·
[Earlier descriptive result](pair-readout-result.md)

| Branch selection | Mean terminal IoU | Better curved branch ranked first |
| --- | ---: | ---: |
| Fixed pixel geometry | 0.2679 | 115/128 |
| Frozen geometry calibration | 0.2736 | 121/128 |
| Exact simulator search with true state | 0.2816 | 128/128 |

Mean calibrated gain was **+0.0057** with a stratified paired
95% interval of **[−0.0015, +0.0148]**. The four stratum means
were +0.0090, +0.0020, +0.0034 and +0.0082. Each stratum
cleared the registered minimum of −0.005.

The calibration changed 38 choices, improving 17 and worsening
21. Better choices gained an average of 0.0761 overlap.
Worse choices lost 0.0271 on average. It tied the fixed baseline
on the other 90 starts. Exact search had mean headroom of 0.0137
over fixed geometry. These results apply to the prescribed
open-loop four-branch menu, simulator and shifted start strata.

## Standalone inference and replay

The standalone Rust scorer reproduced the archived geometry arm's
64 output rows byte for byte. Fresh inference used the same
**249-byte coefficient file**, delivered-image geometry and pixel
scores. The runtime received no forecast vectors or checkpoint.
On one physical CPU core, the 128-case worker took 4.32 seconds
including 1.92 seconds of compilation and 2.32 seconds of
geometry projection, with peak memory of 73.7 MB. Ranking was
below the timing tool's 0.01-second resolution. Independent
pixel-score regeneration took 30.23 ms mean and 33.87 ms p95
per start on the enrollment worker, with simulation and startup
excluded. These measure distinct stages.

All 128 native payloads were unique and disjoint from 224 prior
payloads. Each start had at least two moving-contact branches.
All four strata passed their branch-separation and cold replay
checks. Independent scoring recomputed all 512 terminal polygon
IoUs with zero discrepancy after sealing the candidate outputs.

**Retain fixed pixel geometry as the placement reference.** The
calibrated score is a reproducible, small research candidate with
a positive but uncertain gain on this workload. Close this
frozen-model replication after the registered decision.
[Sealed scores and run pins](geometry-replication-result.json)
