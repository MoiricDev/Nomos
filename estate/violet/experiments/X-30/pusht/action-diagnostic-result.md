# LeWM distinguished action outcomes that its goal score undervalued

On the 32 archived PushT starts with four actions each, LeWM's
forecast was closest to the correct executed endpoint on 93.0%
of action choices. The result dropped to 68.8% when the pusher
circle was omitted from endpoint images. On the two curved pushes,
which apply the same actions in reverse half-order, the forecasts
matched the right pair on all 32 native starts and 31 with the
pusher hidden. The two terminal block polygons differed on all 32
by the prespecified overlap test. [Diagnostic protocol](action-diagnostic-protocol.md)

## The forecasts carried start-specific information

| Diagnostic | Native endpoints | Pusher circle omitted |
| --- | ---: | ---: |
| Correct endpoint among four | 93.0% | 68.8% |
| Average matched-vs-crossed margin for pushes | +0.656 | +0.281 |
| Own-start advantage over seven same-action starts | +0.612 | +0.282 |
| Both curved paths matched in the correct order | 32/32 | 31/32 |

The push-pair margin and own-start advantage were positive on
every start in both views. The result remained positive after
leaving out each of the four headings or each of the eight
orientations. The same-heading replacements held the full action
bank fixed and changed the initial scene. At least two physically
moving contact branches were available per start under the original
gate. Across the three planned push pairs per start, 80 of 96 had
both branches contact and move the block more than five world pixels.
The forecast's native endpoint MSE was 0.280 versus 1.041 for
copying the last frame. It beat that baseline at every start.

The controlled view omits the colored pusher circle while retaining
other native debug drawing. It may retain local contact cues. The
margin is measured in the checkpoint's own encoder space. These
readouts support sensitivity to state, action order and block
outcomes on this grid. They leave physical generalization open.

## Better forecasts alone would miss the goal-score problem

| How a branch was selected | Mean physical terminal block IoU |
| --- | ---: |
| LeWM forecast compared with the goal embedding | 0.257 |
| Actual native endpoint compared with the goal embedding | 0.256 |
| Actual endpoint with pusher omitted compared with the goal embedding | 0.313 |
| Pixel geometry using the available history and action bank | 0.321 |
| Exact simulator search across the four branches | 0.336 |

The original forecast score selected retreat on 30 starts. Scoring
the actual native endpoints selected retreat on 29. Omitting the
pusher on the executed endpoints reduced that count to 21 and
improved physical placement. The executed endpoint arms are oracle
diagnostics with access to the realized futures. The existing
geometry result remains the stronger deployable reference for this
workload. A new LeWM route would need a block-aligned objective
read directly from forecasts and an independently scored fresh
cohort. [Original placement comparison](results.md)

The follow-up froze a block-pose readout and tested it on a fresh
physical cohort. It improved mean terminal pose estimates against a
matched readout. Pixel geometry still achieved higher placement
overlap. [Fresh goal-readout test](goal-readout-result.md)

## Replay and provenance

The independent replay matched 384 history frames and all 128
terminal states, polygons and contact counts exactly. All 128
archived latent goal costs reproduced exactly. Image verification
found zero pixels changed outside the pusher footprint. The
minimum polygon-mask IoUs were 0.879 for visible native pixels and
0.876 with the pusher omitted. All displaced polygon controls had
zero overlap. Three earlier image checks stopped before any
forecasts ran. Their causes and pre-inference amendments remain
in the protocol.

On four physical CPU cores, action forecasts took 6.97 seconds
and peaked at 465 MB including load. The separate endpoint
encoding pass took 8.01 seconds and peaked at 391 MB. A second
arithmetic path recomputed both render margins and goal picks
for all 32 starts. [Sealed aggregate and run pins](action-diagnostic-result.json)
