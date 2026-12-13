# Naming the object and reading its motion were separate bottlenecks

On 12 fresh Perception Test sources, Grounding DINO Tiny plus SAM 2.1
grounded the same two clips as independent detections. Both successes
were no-event clips. A source passed only when the answer had the
exact direction and interval and its cited boxes overlapped the
released target in both playback directions. The primary panel kept
all 12 clips, including the ones with unclear names and empty
detections. [Protocol](protocol.md) · [Perception Test release](https://github.com/google-deepmind/perception_test)

| Method | Correct starting boxes in both views | Sufficient overlap at the true interval | Exact motion pairs | Grounded pairs |
| --- | ---: | ---: | ---: | ---: |
| Static detector box | 3/12 | 1/12 | 3/12 | 1/12 |
| Independent detections | 3/12 | 3/12 | 2/12 | 2/12 |
| Detections associated across checkpoints | 3/12 | 3/12 | 2/12 | 2/12 |
| Detector-seeded SAM 2 | 3/12 | 3/12 | 2/12 | 2/12 |
| Reference-seeded SAM 2, diagnostic | 12/12 | 10/12 | 4/12 | 4/12 |

The detector returned an initial box in 11 of 24 orientations. In
five sources it found a box in both orientations, and in three it
overlapped the intended object by at least half in both. The tracking
arm needed eight grounded pairs, two per original motion class, and
three net gains over the strongest detector-only control. It passed
zero of four upward and zero of four downward sources.

A reviewer who saw only the initial image and published name judged
9 of 24 names visibly unique, 9 unclear, and 6 ambiguous. Only three
sources had a visibly unique name in both views. For example, one
query named a shirt in a frame containing a worn and a folded shirt.
All three visibly unique sources received a starting proposal in both
views. One had adequate detector-box overlap at both starts. With the
true starting box supplied, all three had adequate overlap at the true
support checkpoints and zero had an exact motion answer. This diagnostic
uses a single reviewer and a three-source subset.

The reference-seeded arm gave the same tracker a released starting
box in a separate sandbox. Its stronger tracking evidence and four
exact pairs expose a remaining motion-readout bottleneck under the
frozen thresholds and four-checkpoint schedule. Adequate
overlap can coexist with a center trajectory that changes the
predicted interval. These results support testing a motion readout
on released tracks separately from target selection before evaluating
another combined arm. The frozen independent detections and the
box-seeded tracker provide development controls for those two stages.
Performance on creator footage remains unmeasured for this adapter.

## Execution and review

The 172,249,090-parameter detector evaluated four checkpoints per
batch on the RTX 3060 Laptop GPU. Its BF16 worker took 45.37 seconds
and peaked at 2.02 GiB of sampled GPU memory. The tracker pass for the
11 detector-seeded orientations took 66.17 seconds and peaked at
688 MiB. Its separately invoked 24-orientation reference pass took
116.96 seconds. These are full worker times including validation and
isolation setup. Detector-only arms share the same detector pass with
the combined arm.

An independent scorer and the Rust verifier agreed on all 120
orientation decisions and 480 checkpoint overlap measurements. Both
Rust world routes admitted the same 27 verified outcomes and kept
18 rejections and 75 abstentions unknown. A compact replay archive
preserved the 31 input frames for each source, and readback exactly
reconstructed both orientations for all 12 sources. [Evidence and receipt identities](result.json)
