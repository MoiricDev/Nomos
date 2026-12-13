# SAM 2 improved object citations and missed the advancement gate

The held development panel contained 18 new Perception Test clips from
18 sources. Each orientation received 31 RGB frames at 256 × 144 and the
released box for its first frame. The tracker processed all frames with
SAM 2.1 Hiera Tiny at its native input size. An independent grader certified
the motion direction, exact interval and overlap with the annotated object
at the supporting checkpoints. A source counted only when both playback
directions passed. [Protocol](protocol.md) · [Checkpoint and adapter](README.md)

| Tracking method | Exact motion pairs | Target overlap pairs at true checkpoints | Grounded pairs |
| --- | ---: | ---: | ---: |
| Static starting box | 6/18 | 3/18 | 3/18 |
| Independent template matching | 0/18 | 1/18 | 0/18 |
| Sequential template tracking | 3/18 | 3/18 | 2/18 |
| SAM 2.1 Hiera Tiny | 11/18 | 12/18 | 9/18 |

The learned tracker added seven pairs over the sequential template and nine
over the independent anchor, retaining every success from both. Mean box
intersection over union after the seed was 0.719 for SAM 2, compared with
0.418 for the static box, 0.362 for the anchor and 0.411 for sequential
tracking. Missing estimates contribute zero. The learned model passed
11 of 18 forward orientations and 10 of 18 reverse orientations.

| Original motion class | Exact motion pairs | Target overlap pairs at true checkpoints | Grounded pairs |
| --- | ---: | ---: | ---: |
| Up | 1/6 | 2/6 | 0/6 |
| Down | 5/6 | 6/6 | 5/6 |
| No vertical event | 5/6 | 4/6 | 4/6 |

The preregistered gate required 12 grounded pairs, at least three in
each class, and a gain of at least three over the independent anchor.
It missed the total and class requirements. On the upward-source
subset, even giving the scorer the true direction and interval leaves
only two sources with sufficient target overlap in both orientations.
Giving the recorded motion decisions perfect citations still leaves
only one such source with an exact answer pair. Reverse playback of an
upward source depicts downward motion, so this class result applies to
these six clips and their two seed positions.

## Execution and review

The 38,962,498-parameter checkpoint used 155.9 MB of safetensors storage.
Native BF16 tracking streamed 1,116 frame steps on the RTX 3060 Laptop GPU
with four physical host cores. The bounded worker took 156.3 seconds
including runtime checks and both isolated model loads. GPU device-memory
charge peaked at 688 MiB and returned to baseline. PyTorch reserved
516 MiB in each orientation process. The three frozen CPU controls ran
together in 2.27 seconds on one physical core. These are full-worker
measurements with different resource configurations.

The independent grader reread all 18 source tracks from the pinned
release. Its scores agreed with the Rust verifier on 144 decisions
and 576 checkpoint overlaps. Violet replayed the same decisions
through indexed and scanned world state, committing 36 independently
supported outcomes with exact frame references. The 57 rejected
answers and 51 abstentions remained unknown.

The learned track is a useful development control for following a
marked object. Further qualification needs an independently selected
panel that separates tracking failure, sensitivity to the starting
box and motion classification. Creator footage requires a way to
select and verify the starting object without benchmark annotation.
[Sealed evidence and receipt identities](result.json)
