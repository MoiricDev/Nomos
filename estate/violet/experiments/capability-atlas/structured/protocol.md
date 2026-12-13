# Structured checkpoint interventions

This frozen descriptive study covers the nine released CRAM, EBR, TRM and HRM
task checkpoints in the local public registry. The protocol uses the X-26
checkpoint revisions, staged upstream source and native CPU adapters. The
hypotheses and comparison budgets were reviewed before native output.

## Public fixtures

Reuse the existing ordered X-26 16-pair slice for each CRAM task and select the
next 16 admissible distinct native requests per task from the same pinned test
data. Exclude previous board contents as well as previous source IDs. Use the
first four fresh boards for EBR, TRM and HRM. Use the next four eligible PPBench
golden rows in the original model-ready scan order with the existing vocabulary,
excluding prior board contents. Preserve the public corpus provenance and hash
the separately written requests and keys. Freshness is with respect to the
previous X-26 evaluation slice, with no claim about checkpoint training exposure.

CRAM receives the sourced solution and one deterministic invalid proposal per
board. The X-26 changes are one free Sudoku digit, one edge conflict followed by
canonical renaming, and removal of the middle maze path cell. Preserve old pair
ordering and assign fresh pair order with SHA-256 of the case ID and study
namespace. Grading uses separate keys. EBR and recursive models receive puzzles
alone.

## Fixed arms

All weight interventions change only the listed runtime tensor in memory. Its
original saved values are cloned before intervention. Restore rereads those
values through the same copy path and must reproduce the baseline bytes on the
replayed cases. Scale 0.5 is a dose comparison. The HRM sham is a zero edit to
an equally shaped tensor in a contrasting recurrent level, with matched
operation and shape. Its native call count and removed weight norm are measured
separately. Published checkpoints stay mounted read-only.

| Release | Runtime tensor | Stage |
| --- | --- | --- |
| CRAM Sudoku-Extreme | `W` | Symmetric pair coupling in hard-board energy |
| CRAM graph coloring 8 | `D` | Adjacency-conditioned pair coupling |
| CRAM Maze-Unique | `T` | Shared local offset pair cost |
| EBR Sudoku-Extreme, graph coloring 8, Maze-Hard | `model.inner.level.energy.energy_head.output.weight` | EMA per-cell scalar projection, dE/dz and projected latent descent |
| TRM MLP Sudoku-Extreme | `inner.L_level.layers.0.mlp_t.down_proj.weight` | Token-mixing MLP output in shared recurrent block |
| TRM attention PPBench | `inner.L_level.layers.0.self_attn.o_proj.weight` | Attention output in shared recurrent block |
| HRM Maze-Hard | `inner.H_level.layers.0.self_attn.o_proj.weight` | High-level attention output |
| HRM Maze-Hard sham | `inner.L_level.layers.0.self_attn.o_proj.weight` | Low-level attention output |

CRAM evaluates baseline, half, zero, and restore on all 32 pairs per release.
The primary endpoints are the signed bad-minus-good native energy margins and
per-option energy changes. Hypothesize a nonzero change under the listed
interventions. Check that native half scores equal the midpoint of baseline
and zero scores within `atol=0.001, rtol=0.00001` and that restore scores are
bit-exact. Independently reconstruct the zero-arm score from the remaining
coupling and bias terms. Count strict correct ordering, ties, and shuffled-choice
accuracy separately. Energy ranking measures discrimination between two
supplied proposals.

EBR compares baseline, half, zero, and first-board restore at segments 1 and 2
of a native continuous rollout, with no resets between these steps. Preserve
evaluator EMA selection, CPU float32, initialization seed, puzzle embeddings and
released segment microsteps. The fixed-input first native derivative dE/dz and
the first and second segment latent and logits bound a causal chain. Hypothesize
that zeroing the per-cell scalar projection zeroes the native derivative and
changes the resulting state. Independently reconstruct each first board energy
from the captured scalar head inputs, its weights and the release activation.
Checking fixed-input terms includes the initial latent/first differentiation
point and puzzle embedding byte hashes. Exact task scores are descriptive.

TRM and HRM compare baseline and zero edit at steps 1 and 4 from a single
float32 continuous native rollout, with first-board restore. Both TRM releases
also evaluate the half dose. HRM uses the equal-shape low-level edit as its
third comparative arm. At the first targeted call record input and output byte
hashes and output norm. At both depths record carry states and logits hashes,
then compare naive argmax and exact task results descriptively. Hypothesize
that the first local input is preserved when editing that local projection,
its output zeroes, and subsequent carries and logits change. No prediction is
made about whether any task score improves. HRM uses the existing unmasked
scaled dot-product attention adapter on CPU.

Each sandbox receives at most 240 seconds, one PyTorch intra-op thread and one
inter-op thread, a 1 MiB output limit, and the original isolated environment.
Run it serially through the shared Fedora CPU worker. Report actual calls and
terminal errors, and retain output bytes and input/checkpoint hashes in local
receipts. Freeze the predictions and traces before grading. The analysis checks
exact restore, upstream-input parity, the fixed-stage predictions and task
scores independently of candidate execution. Effects characterize these
tensors, interventions and fixtures.

Numerical effect counts use an absolute threshold of 0.0001 for per-case
energy-margin differences and for the RMSE of corresponding latent and logit
tensors. Raw positive, negative and tie margins and bitwise restore outcomes
are recorded separately. First-call exact isolation tests use byte identities
and literal zero output or gradient. This threshold describes the observed
scale of floating-point effects and does not establish practical task utility.
