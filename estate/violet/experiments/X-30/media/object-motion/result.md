# Following the marked object limited motion grounding

On 18 new Perception Test validation videos, the sequential tracker
produced two answers grounded in the correct object and time interval
in both playback directions. Independent matching to the starting image
produced one such source pair. The static starting-box control produced
zero. All 108 case-orientation-method outcomes were independently
replayed. The sequential tracker missed its registered advancement
gate. [Study protocol](protocol.md) · [Fixed tracker methods](tracker/README.md)

## What counted as an answer

The task asks whether the annotated target moved substantially up,
down, or had no such vertical event across three one-second intervals.
The input shows 31 frames and identifies the target's starting box.
Each playback direction was run in its own offline sandbox, with the
annotation at its own first frame as the seed. The future boxes were
available only to the independent scorer. Directions and intervals
come from the published checkpoint boxes, and the reverse reference
is a deterministic transformation of those boxes.

| Observer | Forward direction and interval correct | Forward grounded | Reversed grounded | Grounded in both |
| --- | ---: | ---: | ---: | ---: |
| Static starting box | 6 / 18 | 0 / 18 | 0 / 18 | 0 / 18 |
| Match each checkpoint to the starting appearance | 3 / 18 | 1 / 18 | 1 / 18 | 1 / 18 |
| Follow the intermediate frames | 8 / 18 | 2 / 18 | 2 / 18 | 2 / 18 |

The sequential arm had a correct direction and interval in both
playback directions on four sources. Two of those pairs also met
the object-overlap check. The other two correctly reported no
vertical event and failed to follow the horizontally moving object
closely enough at the cited checkpoints. Keeping the existing
predicted boxes and supplying the correct interval to the scorer
left only two pairs with enough overlap. This locates a limit in the
frozen tracks. A different answer selector alone could not clear the
12-pair advancement threshold on those tracks.

The static box had higher mean overlap across post-seed checkpoints
than sequential tracking in both orientations. On forward video,
the averages were 0.471 for static and 0.376 for sequential.
Many checkpoints do not mark the decisive movement, and averaging
over them can favor the initial box. The event-specific evidence
test checks the boxes precisely where the answer depends on them.
In the no-event cases it checks all four positions.

## What reached Violet’s world state

The core replay used the existing indexed world and its guarded
history scan on the same observations, proposals and review outcomes.
All proposals remained unknown before independent review. Both routes
then made the same six supported answers available with their exact
frame evidence. The other 64 submitted claims were rejected. The 38
abstentions remained unknown. The test uses benchmark annotation
authority. A deployed observer would need its own independent
source of review evidence.

## Execution and reproducibility

There were six videos per class with no exclusions after enrollment.
The cameras were marked static, all anchors were 30 native frames
apart, and no source appeared in the earlier X-31 roster. The main
tracker pass took 2.07 seconds on one physical CPU core and reached
41.4 MB of worker memory. The separate RGB projection took
34.59 seconds. These are workload timings for all three tracker
arms in both orientations. The tested task uses camera-plane
coordinate changes from released tracks. It provides no result on
open-ended video QA or on mobile cameras.

An independent decode using ordinal trimming reproduced every
forward RGB frame. Reversing those frames reproduced every reverse
projection. The lossless 47.97 MB replay package contains one copy
of each canonical forward window and both seed manifests. To replay,
extract the forward packed RGB files, construct each reverse RGB file
by reversing its 31 whole frames, and verify the per-orientation hashes
before using either isolated seed manifest. The acquisition receipt
pins the original archive generation, per-member CRC and source hash.
[Benchmark data and license](https://github.com/google-deepmind/perception_test/tree/3938d2f1ba3a6b502025741cea4cd73c7b3bdfaf#license-and-disclaimer)

FabricO11y entries **2138–2145** record the preparation, candidate,
proposal, grade, replay archive and diagnosis. Two early stages
stopped on custody path and abstention format differences, before
they could produce a projection or diagnosis. The successful
retries used the same cohort and frozen predictions respectively.
[Machine-readable results and evidence hashes](result.json)
