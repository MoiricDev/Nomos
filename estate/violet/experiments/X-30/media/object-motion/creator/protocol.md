# Native creator footage with a source-defined moving object

The original 3Blue1Brown chapter *Linear Transformations and Matrices*
contains a counterexample to linearity. A red dot marks the origin and
moves three grid units left and two units up. The publication-era
animation source defines the object, transform and camera height.
Score the visible red core in archived footage against that geometric
account. The source renderer's timing and the edited video's
timestamps need an independent alignment check.
[Creator's lesson](https://www.3blue1brown.com/lessons/linear-transformations/) ·
[Scene source](https://github.com/3b1b/manim/blob/4f42f62b3cad4967a8de34506b8c7b1f27c4221a/eola/chapter3.py#L474-L485)

## Input and authority

Use the archived original 1280×720 film with ID `kYB8IZa5AuE`
and SHA-256 `dfd4a607f64cdf29a67f5650a5c2fc8c131681330d654992da988a761848c237`.
Use 31 samples in each of two windows, starting at the first
delivered source frame at or after the requested time. The moving
window starts at 176.5 seconds and samples every third frame. The
nearby quiet window starts at 179.0 seconds and samples consecutive
frames. Bind each presentation timestamp and each decoded RGB frame.
The four scored ordinals are 0, 10, 20 and 30. These windows share
one source scene and overlap in time. The quiet window is a control.

Before model inference, independently derive the reference red core
from the full-resolution RGB. Require a unique eight-connected
component with more than 12 pixels within 26 levels per channel
of Manim red `(252, 98, 85)`. Cross-check the moving endpoints and
quiet position against the source positions `(640, 360)` and
`(370, 180)`, with at most 12 pixels of radial error. Check the
sign and progression between the moving endpoints. Record missing or
ambiguous labels and compare alternate margins of 22 and 30.
If the source and raster disagree, the affected window has
unqualified reference. Keep positive and quiet results separate.
[Historical palette and camera](https://github.com/3b1b/manim/blob/4f42f62b3cad4967a8de34506b8c7b1f27c4221a/constants.py)

The first reference pass found red text in the quiet window. Preserve
that result and check a second reference confined to the author-defined
stationary position. The second pass keeps the timestamps, palette
threshold and component size. It requires a unique component centroid
within 12 pixels of the expected end position. Moving references keep
the first rule. The reference custodian freezes the second result before
opening any candidate outputs.

## Comparisons

Use the same frozen DINO model for the category `dot`, primary
`the red dot` and alternate `small red circle`, in that order on all
four checkpoints. Use the original dimensions and record JPEG
encoding for the detector projection. Compare the existing
confidence-weighted overlap map at each checkpoint, carrying its
first box unchanged, and SAM 2 seeded by that box. The tracker sees
the same decoded pixels projected to 256×144 and one starting box.
Run a reference-first fixed box and an annotation-seeded tracker as
diagnostics. Also run a native-resolution deterministic red
component geometry probe that receives pixels and the palette
criterion. Its measurements are related to the reference definition.
Independent source geometry is required to validate this route.

Report first-frame and all-four support at IoU at least 0.5 for the
visible core, missing boxes, centroid error in native pixels, and
sensitivity to the reference color margin. The reference fixed
box must fail on the moving window and pass on the quiet window.
With one source scene, any supported gain is development evidence.
The result can explain the behavior of a thin geometry or tiny-object
path in these frames. Questions about the story, general tracking in
creator footage, other object scales and the other films have
separate evidence requirements.
