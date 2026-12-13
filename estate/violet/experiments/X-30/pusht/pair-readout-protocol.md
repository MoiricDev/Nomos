# Test frozen LeWM forecasts against physical action preferences

The block-pose readout improved mean terminal position and angle
estimates. It still ranked the two curved pushes correctly on only
19 of 32 held starts, versus 30 for pixel geometry. This comparison
fits directly to physical differences between outcomes. It tests
whether a forecast improves the decision after giving simpler
geometry and current-image controls the same supervision.
[Pose readout result](goal-readout-result.md)

## Enrollment and custody

Use all 160 roots of the completed pose-readout experiment as
historical training. The 32 roots formerly held for that study now
contribute to training. Reuse their already sealed geometry and
forecast streams. Join them to native pixel scores and independent
physical outcomes without copying the earlier image corpus.

Instantiate 64 fresh native starts with opaque IDs in two
32-root strata. Each has distinct heading and block-angle offsets
from earlier rosters. Check that the physical starts and native
candidate payloads were absent from the historical training cohort.
Keep the same four legal 40-action branches and choose each target
before executing a branch. Both strata must pass two cold replay
checks, at least two moving-contact branches per start, and median
best-minus-worst terminal block IoU above 0.05. A failed designated
root prevents enrollment. Record physical headroom over the pixel
heuristic. Candidate inputs contain native pixels, goal, actions and
pixel heuristic scores independently regenerated from those inputs.
Fresh terminal truth stays in the independent score key.

## Matched score models

Each arm produces an additive utility per branch. Start with its
pixel heuristic IoU and add a single learned linear correction.
The geometry arm uses 12 common features: pixel score and its
square, the two ordered half-plan mean actions in T coordinates,
and dot and cross products of their sum and order difference with
the observed goal displacement, and of their sum with the pusher
offset. All geometric features derive from delivered images.

The current and forecast arms each add 64 coefficients. Multiply
each of the four ordered action components by 16 coordinates of
the corresponding image embedding. Use the same orthonormal
projection of 192 coordinates in both arms. It uses 16 disjoint,
equal 12-coordinate signed groups, with a fixed permutation and
signs from SplitMix64 seed 30543. The current arm uses the last
observed embedding for all four branches. Interacting it with the
ordered actions preserves a meaningful distinction between paired
branches. The forecast arm uses the terminal forecast embedding.
Keep the public LeWM checkpoint fixed.

Fit all six unordered pairs per historical start. The response
is the exact physical IoU difference less the pixel-score difference.
Fit the difference of the two branch feature vectors with training
RMS scaling, no pair intercept, and ridge penalty 0.1 on mean
squared loss. A zero-variance column contributes zero. A single
scalar utility per branch gives antisymmetry under pair reversal
and a zero sum around a three-branch cycle. A zero correction
recovers the original pixel heuristic. Choose the highest score
with ties going to the lowest branch index.

## Physical decision

Freeze the trained weights before running the fresh cohort.
Seal the three score arrays in `predictions.tsv` and the frozen
`models.tsv` before opening any fresh terminal key. Bind the
candidate and pixel projections to the independent input manifest.
Recompute terminal polygon overlap and report the exact
four-branch oracle as a bound.

Score every root. Require forecast mean physical IoU gain of at
least 0.005 over the uncalibrated pixel score and a positive lower
root-paired 95% percentile bound against uncalibrated pixel,
calibrated geometry and the matched current-image arm separately.
Use 10,000 whole-root resamples with seed 30542. Report results by
stratum, forecast overrides and harm against the pixel arm, and
the opposite-order curved pair. The fixed cohort limits inference.
A miss closes this checkpoint and action menu's tested ranking
line. New evidence for a materially different task or mechanism
would be needed to reopen it. The earlier forecast and pose
findings retain their original scope.
