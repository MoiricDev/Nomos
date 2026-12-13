# Structured capability evidence

The structured panel links released CRAM, EBR, TRM and HRM weights to native
energy calculations, descent gradients and recurrent activations. Each link
resolves to a stored tensor with a byte digest, a named execution site and a
controlled runtime edit. The [protocol](protocol.md) specifies the task,
intervention, observation depths and acceptance checks. The
[fixture lock](fixture-lock.json) identifies the public cases, inputs and keys.

[Results](result.json) joins the frozen predictions and compact measurements
to the checkpoint revision and weight atlas. [Claims](claims.json) provides
the module and stored tensor names for lookup. Case-level prediction and
stage traces stay in the local archive referenced by the results. The first
complete grading pass also retains expanded case measurements at
`capability-atlas-01/structured/grade-01/result.json` in that archive.

## Observations

Zeroing the CRAM coupling changed all 16 fresh signed margins in each task.
The half-dose scores matched the midpoint of the baseline and zero arms. A
separate calculation reproduced the residual zero-arm energies, and the
baseline replay matched the older 16 rows for each task.

| Fresh CRAM pairs | Strict good ordering at baseline → zero | Median signed margin at baseline → zero |
| --- | --- | --- |
| Sudoku-Extreme | 16/16 → 0/16, with 16 ties | 2.128 → 0 |
| Graph coloring 8 | 16/16 → 10/16 | 14.185 → 0.157 |
| Maze-Unique | 16/16 → 16/16 | 3.266 → 0.675 |

The EBR first differentiation point, puzzle embedding and scalar-head input
were bit-identical across edits. Removing the scalar projection zeroed the
first native gradient and changed the end-of-segment logits on all four
boards for each of the three releases. The released baseline made 21
gradient calls at segment one and 42 at segment two per board.

The edited TRM and HRM modules produced zero on their held-fixed first
projection inputs. All four boards in each release showed changed depth-four
logits. The HRM low-level control used the same zero edit and tensor shape.
At depth four it ran 16 times per board and the high-level projection ran
eight, which bounds interpretation of their different effects.

| Fresh rollout panels | Baseline exact at early → late depth | Late exact after zero edit |
| --- | --- | --- |
| EBR Sudoku-Extreme | 3/4 → 3/4 | 0/4 |
| EBR graph coloring 8 | 3/4 → 3/4 | 0/4 |
| EBR Maze-Hard | 3/4 → 3/4 | 0/4 |
| TRM MLP Sudoku-Extreme | 2/4 → 4/4 | 0/4 |
| TRM attention PPBench | 0/4 → 4/4 | 0/4 |
| HRM Maze-Hard | 1/4 → 4/4 | 3/4 high-level, 0/4 low-level |

Weights and observed tensors restored bit for bit on the replayed inputs.
The restore arm covered 32 pairs per CRAM checkpoint and the first board per
rollout checkpoint. Exact task counts are descriptive for these public
slices. Energies use their native units, and the stage effects characterize
the named weights and the specified edits.

## Replay

Use the corresponding immutable candidate revision from the results. A fresh
attempt stem keeps previous evidence available.

```bash
survey=/data/violet/public-models/module-survey-01
archive=/data/violet/public-models/capability-atlas-01/structured
key=cram/sudoku
attempt=cram-sudoku-replay-01
flock "$survey/cpu.lock" workflow/run-cpu --physical-cores 1 \
  --receipt "$archive/$attempt.worker.json" -- \
  /usr/bin/python3 -B experiments/capability-atlas/structured/launch.py \
  "$key" "$archive/fixture-01" "$archive/$attempt"
```

Repeat with a distinct stem and its design key for each checkpoint. A checkout
containing the grading source can aggregate any completed subset by listing
the corresponding stems. The analyzer records pending checkpoints and preserves
failure receipts supplied alongside completed attempts.

```bash
flock "$survey/cpu.lock" workflow/run-cpu --physical-cores 1 \
  --receipt "$archive/grade-replay-01.worker.json" -- \
  /usr/bin/python3 -B experiments/capability-atlas/structured/analyze.py \
  "$archive" "$archive/grade-replay-01" "$attempt"
```
