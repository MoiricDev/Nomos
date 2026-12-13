# A native animation exposes the difference between position and extent

The original 3Blue1Brown film contains a small red dot that marks the
origin of a grid. Its publication-era animation source moves the
origin three units left and two units up. The native footage confirmed
the predicted endpoints to within one pixel for the independent
reference. The largest visible red core was 16 pixels wide at 1280,
and the smallest scored one was seven pixels wide.
[Creator lesson](https://www.3blue1brown.com/lessons/linear-transformations/) ·
[Source scene](https://github.com/3b1b/manim/blob/4f42f62b3cad4967a8de34506b8c7b1f27c4221a/eola/chapter3.py#L474-L485) ·
[Protocol](protocol.md)

The two windows overlap within one scene. The moving window spans
176.510 to 179.513 seconds. The quiet control spans 179.012 to
180.013 seconds. Score the visible red core at four checkpoints
per window using box IoU of at least 0.5.

| Route | Moving checkpoints supported | Quiet checkpoints supported |
| --- | ---: | ---: |
| Repeated mapped Grounding DINO | 0/4 | 0/4 |
| Keep the mapped starting box fixed | 0/4 | 0/4 |
| SAM 2 from the mapped starting box | 0/4 | 0/4 |
| SAM 2 from the source-reference starting box | 1/4 | 4/4 |
| Keep the source-reference starting box fixed | 1/4 | 4/4 |
| Native-resolution red-component probe | 4/4 | 2/4 |

The mapped-seeded tracker kept its box center within 3.31 native
pixels of the target centroid at every moving checkpoint and
within 0.81 pixels at every quiet checkpoint. Its box was too large
for the half-IoU rule. Repeated detection drifted by 27.13 pixels at
one moving checkpoint and by as much as 593.63 pixels in the quiet
window. The tracker preserved useful position evidence under these
conditions. An evidence contract can keep a point estimate separate
from the extent of a mask or a box.

The native probe used the author's palette and a compact-component
rule. It received no expected coordinates or timestamps. Its
moving-window centroids were at most 0.84 pixels from the reference
centroids. Its endpoints were 1.04 and 0.87 pixels from the exact
source-predicted poses. It abstained at two quiet checkpoints as
other red components entered the frame. The first palette-only
reference also became ambiguous there. A blinded second reference
limited the quiet object to the independently specified author-source
position and kept the original four frames and the original
moving labels. The moving window's last reference was ambiguous
at the wider color tolerance. Record these cases when using strict
visual support or comparing across palettes.

The measured concern is localization of a small known graphic. Its
native pixels support a typed coordinate observation grounded in a
source frame. The motion describes a mathematical example about
preserving the origin. The experiment supplies no measured claim
about understanding the lesson or tracking native objects in
Veritasium and Kurzgesagt. Their earlier audiovisual question
scores remain the applicable evidence for those films.
[Creator question-answering evidence](../../../disposition.md)

## Runtime and replay

Grounding DINO handled eight checkpoint JPEGs as three prompts per
image in one bounded GPU worker. The adapter took 30.07 seconds,
with 3.07 seconds in inference. SAM 2 took 43.22 seconds for four
clip-and-seed pairs, with 12.82 seconds in inference. Sampled device
peaks were 1,690 and 688 MiB respectively on the RTX 3060 Laptop GPU,
with zero charge after each dispatch. The matched tests stream
31 frames per clip at 256×144 for SAM 2, which leaves about one
to three source-core pixels across. The experiment did not isolate
the effects of resampling and checkpoint behavior.

The first tracker projection stopped when FFmpeg selected an implicit
standard-input protocol outside its allowlist. The retry selected the
explicit pipe protocol and used the same model choices and input
frames. The Rust mapper replayed the earlier DAVIS choices byte for
byte. The older default media registry used a case-mismatched ID for
this film. New intake now uses the creator-confirmed ID
`kYB8IZa5AuE`. The historical availability record remains a snapshot
of the earlier probe.

To reconstruct the native windows, run the frozen `extract.py` with
the archived source and an empty output directory. The reconstructed
window manifest and both decoded streams matched the first extraction
byte for byte before the 171,417,600 derived RGB bytes were retired.
The archive, timestamp and frame hashes, model inputs and scores are
retained. [Machine-readable evidence](result.json)
