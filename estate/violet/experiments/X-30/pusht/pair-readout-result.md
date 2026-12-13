# Calibrated geometry led the direct physical ranking trial

Violet fitted three small corrections to the same pixel heuristic
using actual differences in physical placement. The geometry-only
correction achieved the highest mean overlap among deployable
arms. Adding frozen LeWM forecasts improved the point estimate
over uncalibrated pixel geometry and fell short of the registered
gate against the strong controls. [Frozen protocol](pair-readout-protocol.md)

## Fresh simulated placements

All arms received the same four legal 40-action plans at each of
64 fresh starts. The endpoint is physical T-block intersection
over union (IoU) with the target pose. Higher is better.

| Score used to choose a plan | Mean terminal IoU | Better curved branch ranked first |
| --- | ---: | ---: |
| Fixed pixel geometry | 0.2777 | 51/64 |
| Calibrated pixel geometry | 0.2876 | 56/64 |
| Calibrated geometry plus current image embedding | 0.2859 | 55/64 |
| Calibrated geometry plus LeWM forecast embedding | 0.2858 | 57/64 |
| Exact simulator search with true state | 0.2958 | 64/64 |

| Forecast correction compared with | Mean paired IoU difference | Paired 95% interval |
| --- | ---: | --- |
| Fixed pixel geometry | +0.0081 | [−0.0005, +0.0183] |
| Calibrated pixel geometry | −0.0018 | [−0.0053, +0.0012] |
| Matched current embedding | −0.00005 | [−0.0043, +0.0042] |

The forecast correction changed 22 choices relative to fixed
geometry. Twelve improved placement and ten worsened it. Mean
change among improvements was +0.0659. Mean change among worse
choices was −0.0271. Its mean advantage was concentrated in one
of the two designed heading and orientation strata. The point
gain was −0.0010 in the first and +0.0173 in the second.
Both strata used 32 independent simulator starts.

In a descriptive comparison, the geometry-only calibration gained
+0.0099 mean IoU over fixed geometry, with a paired interval of
[+0.0013, +0.0201]. It improved 12 cases, worsened six and tied
46, with mean gains of +0.0037 and +0.0161 in the two strata.
This contrast was examined after the primary result and supports
a fresh geometry-calibration trial.

That trial used the unchanged 12 coefficients on 128 new starts.
It gained 0.0057 mean physical IoU, with a paired interval
crossing zero. [Prospective replication](geometry-replication-result.md)

## Scope and disposition

The same forecast checkpoint has already shown action
correspondence and better pose estimates on related workloads.
On this fixed menu, direct physical supervision improved the
ranking point estimate over raw pixel geometry, and calibrated
geometry achieved slightly more. The registered forecast gate
failed across all three controls. Close this checkpoint's
tested placement-ranking line for this branch menu. Keep pixel
geometry as the reference, with its learned calibration as a
candidate for independent replication. Retain the forecast
and pose results for their measured capabilities.
[Action-consequence diagnostic](action-diagnostic-result.md) ·
[Fresh pose comparison](goal-readout-result.md)

The fit reused 160 previously scored starts, including the 32
formerly held for the pose study. An independent payload check
verified 64 mutually distinct fresh cases and zero exact
matches with historical inputs after removing their IDs. Both
strata passed the contact, movement, and branch-separation
criteria. Independent grading recomputed all 256 terminal
polygon scores exactly. Physical keys stayed outside the
candidate sandbox and remained closed until all scores were
sealed.

The three fitted readouts occupy 3,408 bytes. On four physical
CPU cores, the held worker took 12.67 seconds and peaked at
396 MB. Geometry projection took 1.27 seconds, forecast
inference including model load took 10.19, and final utility
scoring took 0.01. These timings cover the candidate worker,
with the independently prepared pixel baseline scored from
its delivered projections. [Sealed aggregate and run pins](pair-readout-result.json)
