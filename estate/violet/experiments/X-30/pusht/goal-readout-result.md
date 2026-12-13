# Better pose estimates fell short on physical placement

Violet attached a small block-pose readout to the frozen LeWM
checkpoint. It estimated the terminal block position and angle
more accurately than an equally sized readout using the current
image representation. Its selected actions reached less of the
physical target than pixel geometry did. This tests whether the
forecast signal from the earlier diagnostic transfers to a
deployable goal score. [Protocol](goal-readout-protocol.md) ·
[Earlier action-consequence diagnostic](action-diagnostic-result.md)

## Fresh physical endpoint

On 32 held starts, each method selected from the same four legal
40-action branches. The target was fixed before executing branches.
Higher terminal intersection over union (IoU) means the block
finished closer to the specified placement.

| Action selection | Mean terminal IoU |
| --- | ---: |
| Forecast embedding with block-pose readout | 0.2348 |
| Current embedding with matched block-pose readout | 0.2447 |
| Original LeWM image-embedding goal score | 0.2553 |
| Pixel geometry with the same delivered inputs | 0.2575 |
| Exact simulator search with true state | 0.2847 |

Forecast readout minus pixel geometry was −0.0227, with a paired
95% interval of [−0.0533, +0.0174]. Forecast readout minus the
matched readout was −0.0099, with an interval of [−0.0401, +0.0295].
The advancement gate required at least +0.005 mean IoU against
pixel geometry and strictly positive lower bounds against both
controls. It failed. Exact search left +0.0272 mean headroom over
pixel geometry on this action bank.

## The forecast helped estimate pose

| Held diagnostic | Forecast readout | Matched current readout |
| --- | ---: | ---: |
| Mean terminal centroid error | 32.05 world pixels | 36.51 world pixels |
| Mean absolute terminal angle error | 0.208 rad | 0.256 rad |

Median starting-image registration error was 0.65 world pixels
and 0.30°. Calibration on 32 different development starts met
the prespecified registration floors. It showed the same direction
in mean terminal pose errors. The fixed ridge fit used 96 separate
starts. Only the fitting process received terminal pose labels.
Both readouts used the same feature count, action and geometry
features, and regularization. The cohort separates fit and held
headings and starting angles.

The two opposite-order curved pushes had different physical
goal scores on every held start. A descriptive readback found
that the forecast readout ordered them correctly on 19 of 32
starts. The matched current readout got 20, the original LeWM goal
score 22, and pixel geometry 30. The forecast readout was closer
to the size of the actual difference in terminal angle, with mean
absolute error 0.383 rad versus 0.498 rad. It got the sign of that
difference right on 21 starts, versus 24 for the matched readout.
These separate outcomes explain why a smaller average pose
error can coexist with weaker action inequalities.

## Disposition and cost

Keep pixel geometry as the placement reference. Retain the frozen
forecaster and pose decoder as research tools for observable
state. Better average estimates of position and angle need
separate evidence that they improve relative action scores.
The estimates and choices are scoped to the fixed four-branch
menu, two-dimensional simulator, and released checkpoint.

The follow-up fitted action scores directly to physical outcomes.
The forecast correction gained overlap over fixed geometry,
and the calibrated geometry arm achieved a slightly higher mean.
[Physical preference comparison](pair-readout-result.md)

The two fitted readouts occupy 49,942 bytes together. On four
physical CPU cores, held prediction used 8.32 s and peaked at
396 MB. The wall-time breakdown is 0.77 s for observed geometry,
6.53 s for frozen rollout including checkpoint load, and 0.03 s
for the two readouts together, with compilation and checks charged
separately. Independent grading recomputed all 128 held terminal
polygon IoUs exactly. [Sealed aggregate and run pins](goal-readout-result.json)
