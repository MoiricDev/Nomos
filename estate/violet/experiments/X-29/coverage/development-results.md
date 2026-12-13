# Native development readbacks

The [protocol](protocol.md) fixes the public development fixtures and comparisons. Raw predictions and worker receipts are under `/data/violet/x29-runs/coverage`. [Readback manifest](development-receipts.json)

## Next-Concept Modeling Sudoku

The Medium and Hard generator/tokenizer pairs each contain 162,376,412 weight bytes. The fixtures use rows 16–23 of the official matching difficulty. Both models received only the 81-cell inputs. A separate Rust 1.100.0 solver read the same inputs. The scorer checked shape, given cells, the Sudoku constraints and the published solution.

| Checkpoint | Given cells preserved | Valid and exact | Exact solver valid and exact | Worker wall time | Peak RAM |
| --- | ---: | ---: | ---: | ---: | ---: |
| Medium | 8/8 | 8/8 | 8/8 | 6.52 s | 479 MB |
| Hard | 8/8 | 7/8 | 8/8 | 6.77 s | 830 MB |

Hard case `sudoku-hard-0019` preserved every clue while violating at least one Sudoku constraint. It matched 77 of 81 published cells. The Hard replay reproduced the native prediction file byte for byte. The first Medium attempt stopped at the X-27 adapter's Easy-only guard. The retry explicitly selected the official Medium task identity. Model weights, sampling and scoring followed the frozen protocol. These 16 rows measure native behavior on the named development fixtures. The difference between Medium and Hard combines model and input difficulty.

[Official weights](https://huggingface.co/hazyresearch/ncm-checkpoints/tree/d342ce8aaea58830eef3b8ad473664673e41f692/sudoku) · [Official data](https://huggingface.co/datasets/hazyresearch/ncm-datasets/tree/6580ba41a4b0a976dde876fbe84d25327617b0e6) · [Runner](ncm_sudoku.py)

## THRML Ising

All five original Ising tests passed under the bounded two-core CPU worker. The clamped five-spin chain's sampled distribution met the authored accuracy threshold against enumeration. Both streaming-moment checks and both gradient checks passed. Total worker time was 35.34 seconds and peak RAM was 704 MB. JAX 0.12.1 warned that one small bit-index enumeration used 32-bit integers in place of the requested 64-bit type. Physical device energy, throughput and full-task image quality require device or generation evidence.

[Official test source](https://github.com/extropic-ai/thrml/blob/429577c7da92d2c9f6482aca17becde735759a6d/tests/test_ising.py) · [Runner](thrml_ising.py)

## Plate holographic recall

On the first eight queries from Plate's Table VIII, direct convolution and cleanup recovered 6/7 present fillers. Cleaning the intermediate frame before the second unbinding recovered 7/7. The direct route incorrectly selected the whole nested cause frame on table row 7. Looking up the intermediate frame restored the fish filler, which then led the next item by 0.2713 dot-product units. Both vector procedures emitted a candidate for the one absent role, with a margin of 0.0332. The exact role record returned all seven present fillers and represented the absent role as missing. These observations describe a new deterministic 512-dimensional draw that followed the original construction. The published random vectors were unavailable.

[Plate, §X and Table VIII](https://redwood.berkeley.edu/wp-content/uploads/2020/08/Plate-HRR-IEEE-TransNN.pdf) · [Rust reference](plate_hrr.rs)

## Additive and delta fast weights

Both DPFP-1 arms received 512 matched optimizer steps on the authors' generated 40-token replacement task. Each of the eight fresh native evaluation streams used 20 tokens and queried every present distinct key. The upstream evaluation method derives the shorter stream length from the key vocabulary size. It yielded 106 queried keys, including 40 whose associated value changed during the stream.

| Arm | All exact | Exact after a value change | Single or unchanged value | Mean half squared error | Fit time |
| --- | ---: | ---: | ---: | ---: | ---: |
| Additive | 83/106 | 17/40 | 66/66 | 0.099852 | 2.72 s |
| Delta | 106/106 | 40/40 | 66/66 | 0.001566 | 25.42 s |
| Exact latest-write map | 106/106 | 40/40 | 66/66 | — | — |

The delta arm corrected 23 additive misses, all on rewritten keys. Its short-budget CPU fit used 9.36 times the additive arm's wall time. This result concerns replacement in the authored synthetic task at this width and fit allowance. It leaves language transfer and accelerated kernel cost open.

[Official code and task generator](https://github.com/ischlag/fast-weight-transformers/tree/ebe13ea2e6409da91d12d22175f4f6efe8bf2f0a) · [Runner](fast_weight.py)

## Modern Hopfield bit-pattern classification

Eight original held-out bags comprised four positives and four negatives. Six released notebook variants saw the same native fit examples and eight epochs in the same shuffled order. The original notebook schedules 250 epochs. Direct set membership learned the eight patterns exclusive to positive fit bags and classified all eight held-out bags correctly.

| Arm | Correct | Mean binary cross-entropy | CPU fit time |
| --- | ---: | ---: | ---: |
| Association | 5/8 | 0.673219 | 0.94 s |
| Adapted association | 5/8 | 0.676604 | 4.20 s |
| Pooling | 6/8 | 0.669018 | 0.94 s |
| Adapted pooling | 6/8 | 0.676403 | 2.37 s |
| Lookup | 3/8 | 0.767501 | 1.83 s |
| Adapted lookup | 2/8 | 0.775731 | 1.72 s |
| Exact set control | 8/8 | — | — |

An independent calculation from the frozen logits recovered the same per-arm exact counts and losses. The worker took 13.93 seconds and peaked at 232 MB. The results cover this eight-epoch fit and balanced public panel. They leave the original 250-epoch comparison open.

[Official notebook](https://github.com/ml-jku/hopfield-layers/blob/f56f929c95b77a070ae675ea4f56b6d54d36e730/examples/bit_pattern/bit_pattern_demo.ipynb) · [Runner](hopfield_pattern.py)

## ARC-VSA search

All four ARC-AGI-1 and four ARC-AGI-2 cases reached the authored
object and operation search after passing the 4,096-dimensional
representation checks. Each reached its 90-second limit before returning
a prediction. The identity control scored 0/4 tasks and 0/5 queries per
split. The independent readback checked the unchanged demonstrations and
query inputs against the original ARC files, recomputed the identity
score and recorded all eight timeout exits and absent prediction files.
The completed harness took 720.21 seconds and peaked at 2.284 GB. Its
zero completed predictions establish a runtime limit for this
configuration. Accuracy among completed predictions is undefined.

Earlier attempts used the same eight cases. The standalone `sspspace`
package first rejected the author's `domain_bounds` argument. The pinned
VSA Gym implementation supplied the right interface but produced 4,095
coordinates. The third attempt retained its paired phases and inserted the
zero-phase Nyquist bin required for the released 4,096-coordinate solver.
Each candidate process checked convolution composition and inverse
round-trip before native search. Those checks qualify the mathematical
representation under the staged dependency. Exact historical dependency
identity remains unresolved.

[Released solver](https://github.com/ijoffe/ARC-VSA-2025/tree/c031a9c6b4885ab03b28fbfdcd97b6b3693df564) · [Protocol and dependency compatibility](protocol.md#arc-vsa) · [Query-visible receipts](development-receipts.json)

## RWKV-7 Pile state carry

The original 164M checkpoint's 50,304-logit output was measured after
64 prefix tokens and 32 fixed suffix tokens on each of eight WikiText-2
test articles. The native tokenizer is the released GPT-NeoX-20B tokenizer.

| Arm | Exact next token | Mean target NLL |
| --- | ---: | ---: |
| Carried prefix state | 5/8 | 1.575608 |
| Reset before the suffix | 4/8 | 3.429088 |
| Uninterrupted 96-token pass | 5/8 | 1.575611 |

Carry reduced target NLL on six of eight articles. Carried and
uninterrupted runs had the same top token on all eight, with maximum
absolute logit variation of 0.00006104. Independent recomputation directly
from the frozen logits recovered each exact match and likelihood. The
single-worker CPU run took 16.21 seconds and peaked at 1.398 GB. These are
within-checkpoint results on native tokenizations of eight public texts.

[Checkpoint](https://huggingface.co/RWKV/RWKV7-Goose-Pile-PTH/tree/baf4769de31464d3d400abaf81222ea32b3db935) · [Protocol](protocol.md#rwkv-7-pile-state-carry) · [Query-visible receipts](development-receipts.json)

## ARC Prize TRM ARC-AGI-1 task index

The native converter reconstructed 876,406 unique puzzle and augmentation
identifiers, matching the learned table's 876,406 rows. The checked result
contains the blank row at index 0 and canonical rows for all 381
single-output public evaluation tasks. The SHA-256 of the complete
reconstructed mapping is
`d520203c18dfff43e4b45243928e4804bde75a884def4ee99a79b51180c71487`.
The converter, grid helpers and ordered input/label files match the
October 2025 source, with the published seed and augmentation allowance.
This qualifies the reconstructed IDs for the registered CPU probe.
Exact original row identity remains unverified without the
checkpoint-producing run's mapping artifact. Reconstruction used 171.25
seconds and 335 MB peak worker memory.

[Publisher checkpoint](https://huggingface.co/arcprize/trm_arc_prize_verification/tree/55ced5dd59de74c52f53d47aa2898232b5a15b7a/arc_v1_public) · [Protocol](protocol.md#arc-prize-trm-arc-agi-1-task-identity-and-recursion) · [Query-visible receipt](development-receipts.json)

### Fixed-depth run

The 240-second first/16th-tick probe completed two of eight planned
case pairs and timed out during the next case. With reconstructed IDs,
one of the two scored grids was exactly correct at tick 1 and tick 16.
Blank-ID and identity controls scored 0/2 on those same cases. The
exact match was case `00576224`, and `009d5c81` missed under every
readout. The bounded worker took 240.10 seconds and peaked at 4.136 GB.
The two completed paired forwards took 82.68 and 45.51 seconds.
Independent grading from the frozen public grids reproduced each
exactness outcome. The elapsed cap leaves six planned depth-16
outcomes missing.

[Probe protocol](protocol.md#arc-prize-trm-arc-agi-1-task-identity-and-recursion) · [Query-visible receipt](development-receipts.json)

### First-tick-only run

The separately frozen first-tick worker produced all eight planned pairs.
Reconstructed identifiers returned 4/8 exact grids. The blank-ID and
identity controls each returned 0/8. The two overlapping first-tick
pairs also matched the earlier fixed-depth run grid for grid. An
independent scorer checked each recorded output against the original
release's answers. The worker took 28.30 seconds and peaked at 4.224 GB.

The result shows dependence on the supplied reconstructed task
identifiers in this configuration. The checkpoint was fit with
demonstrations from these public tasks, and the run used canonical
orientation with a single prediction. The original release evaluates
with augmented voting. Six of eight depth-16 outcomes remain missing.

[First-tick protocol](protocol.md#first-tick-only-follow-up) · [Query-visible receipt](development-receipts.json)
