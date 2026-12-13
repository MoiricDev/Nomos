# Test a block-aligned objective on frozen LeWM forecasts

LeWM forecast vectors distinguished realized PushT outcomes. Its
image-embedding goal score chose poor placements even after replacing
forecasts with executed endpoints. Test whether a small readout of
the same frozen forecast vectors can support better physical choices.
Only pixels, the goal image, and the four legal action sequences are
available at prediction time. [Prior diagnostic](action-diagnostic-result.md)

## Cohorts and inputs

Reserve 160 new simulator starts under a fixed hash assignment.
Use 96 for fitting, 32 for development calibration, and 32 for
independent scoring. Development and held headings and initial block
angles use disjoint offsets. Preserve separate manifests and require
new initial states and simulator seeds relative to the earlier native
rosters. Each case has a common 10-action history and the same four
types of 40-action plans: straight, two opposite-order curves, and
retreat. Set the target pose before executing any branch.

Before inference, independently require legal action magnitudes,
identical branch histories, two cold-repeat checks per main split,
at least two branches that contact and move the block more than five
world pixels on each root, and median best-minus-worst physical
IoU greater than 0.05 per main split. The stage records exact
oracle-over-pixel headroom for later interpretation. Candidate files
have opaque IDs, the starting frames, a goal image, and actions.
Only fit examples receive actual terminal centroid and angle labels.

## Fixed pose readouts

Use the observed block colors to estimate its centroid and major
axis from the last history image. Orient the major axis by the
signed third spatial moment of the asymmetric T. For each plan,
compute the observed pusher offset and the two ordered half-plan
mean action vectors in the block's frame. Keep the entire model
checkpoint frozen. Append the 192 features of the terminal LeWM
prediction minus the last observed embedding. The matched control
uses the unchanged last observed embedding in those same columns,
with the same geometry, action features, dimensions and training
data.

Use a single linear ridge for each representation with fit-only
column standardization, unpenalized intercept, and penalty 0.1 on
mean squared loss. Predict the local centroid displacement in
units of block width, plus the sine and cosine residual of the
terminal angle relative to the starting block. Apply the known T
shape to that pose and rank its predicted raster IoU against the
delivered goal silhouette. The goal enters only this final ranking.
Resolve score ties by the lowest branch index.

Freeze fitted readouts before inspecting independent calibration
results. The calibration check requires finite predictions, a median
initial visual centroid error at most eight world pixels, and median
wrapped starting angular error at most 20 degrees. Record terminal
pose accuracy and physical branch selection descriptively. A
calibration error leads to a new study configuration before any held
inference. Calibration never changes this fit or penalty.

## Held endpoint and decision

Seal both prediction streams and the fitted models before grading.
Use physical T polygon IoU at the branch's executed endpoint. Compare
the forecast readout against the matched observed-embedding readout,
pixel geometry with the same delivered inputs, and the original
LeWM latent goal score. Report exact four-branch search with true
simulator state as an oracle upper bound. Report centroid/angle
errors and opposite-order branch ranking so that averaged
contact-induced rotations remain visible.

Advance only if all 32 outputs are admissible, the mean forecast
readout gain over pixel geometry is at least 0.005 absolute IoU,
and the lower ends of root-paired 95% percentile bootstrap intervals
are positive against both pixel geometry and the matched readout.
Resample 32 whole roots 10,000 times with seed 30541. Keep model
loading, frozen rollout and readout overhead visible. Scope the
intervals to the designed cohort and the outcome to the tested
four-branch allocation. [Original physical comparison](results.md)
