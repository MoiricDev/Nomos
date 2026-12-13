# Diagnose what LeWM distinguishes about a push

LeWM forecasts future image embeddings conditional on actions.
Earlier Violet results showed strong logged-frame forecasting but
weak physical goal ranking on a contact-rich PushT roster. This
retrospective measurement uses the 32 original native starts from
that roster to distinguish poor action forecasts from a goal score
that can prefer an inferior physical outcome. It gives the archived
model another reading in its native representation.
[LeWorldModel paper](https://arxiv.org/abs/2603.19312v3) ·
[Frozen X-30 test](protocol.md) · [Prior placement result](results.md)

## Isolation and replay

The same published LeWM checkpoint and native four-branch action
menu apply. Verify the earlier stage input, archive, normalization,
simulator, weight and source pins. Independently re-execute the
common prefix and each 40-action branch. Require exact history
pixels, action arrays, terminal states, physical block polygons and
contact counts against the archive. Require archived goal IoU and
movement agreement within (10^{-12}).

Render real native endpoints immediately after the final step. For
the controlled rendering, omit only the pusher's circle through the
renderer after execution and verify unchanged block geometry. Check
both renders against an independently rasterized block polygon.
Require visible and isolated mask IoU at least 0.85 and native
visible block retention at least 0.995. An unverified branch keeps
the retrospective result incomplete.

The first replay stopped at the image check. The pinned simulator
draws the shape interiors at 1.2 times their base color, clipped to
the byte range, and uses the base color around the outline. Use
both renderer-defined shades for the block mask and pusher
occlusion. Keep the geometry floors and frozen physical inputs.
Check a displaced polygon as a negative control before admitting
replay. Forecast and endpoint scores were unopened at this amendment.

The second replay stopped at native mask retention. Color bands
can include mixed pixels where the anti-aliased pusher overlaps the
block. Define visible retention outside the pusher footprint using
its measured center and circle radius with a rasterization margin,
independently of the pixel color classifier. Require exact RGB
agreement outside that footprint and check that the offscreen
render omits the pusher. The retention and geometry floors stay
fixed. No forecast or endpoint encodings had run.

The third replay found 151 changed pixels outside the pusher
footprint on the first branch after moving and reindexing the
pusher. The isolated and visible polygon IoUs met their floors.
Hold physical state fixed and suppress the matching pusher circle
in the native drawing callback instead. Require all unchanged
checks, including exact RGB agreement away from the pusher.
The controlled view retains the renderer's other debug drawing,
which can include local contact cues. Forecast and endpoint
encodings remained unopened at this amendment.

One offline model process receives the historical start pixels,
action bank and declared goal. It emits four endpoint vectors,
the last observed vector and four original latent goal costs.
Freeze these outputs before encoding executed endpoints in a
second offline process. The second process sees only terminal
images and the declared goal. Grade after sealing both streams.
Require the archived four goal costs within (10^{-6}) and
native horizon-two parity before interpreting any differences.

## Endpoints

For a pair of branches (i,j), compute half the difference between
crossed and matched squared-distance sums in the 192-coordinate
encoder space. A positive margin favors the actual pairing. The
primary statistic averages the three pair margins among the
planned push branches, then the 32 starts equally. A separate
retreat comparison uses the three pairs with the fourth branch.
Report same-index forecast MSE against copying the last observed
frame and tie-adjusted four-way nearest-endpoint retrieval.

Use the same fixed forecasts against the renders with the pusher
removed. Inspect the two curved branches separately because they
contain the same actions in opposite half-orders. Give a
two-way match half credit for a tie within (10^{-9}) MSE.
Report the subset with pairwise physical block polygon IoU at most
0.95. The full planned-push denominator stays fixed. Report
movement and contact coverage separately. To distinguish a
start-specific signal from a heading and plan-template signal,
compare the own-start margin with the mean margins from all
seven other starts with the same verified action bank. Use the
four-heading, eight-orientation design to show leave-heading and
leave-orientation sensitivity. All aggregates describe this
fixed roster.

As a goal-score diagnostic, select each start's branch using the
embedding of its actual executed endpoint and the original goal
embedding. Independently measure the resulting physical block
IoU. Compare that result with the original forecast-based
selection, the same-information pixel geometry baseline, and
exact simulator choice. The executed-endpoint route is an oracle
diagnostic. It has access to actual future outcomes.

Native pairing evidence that disappears with the pusher removed
is compatible with pusher tracking. A retained pairing margin
supports block information in the tested representation. Removing
the pusher changes the input distribution, so an isolated failure
also leaves encoder sensitivity open. A strong goal score on
executed endpoints alongside weak forecast selection localizes
some of the error to forecasting. Weak goal scores even with
true endpoints implicate the score or representation. This
retrospective result cannot promote a physical action policy.
