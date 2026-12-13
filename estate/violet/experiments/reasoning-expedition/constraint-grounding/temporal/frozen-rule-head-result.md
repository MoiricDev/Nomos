# Frozen Qwen readout trailed native retrieval and contextual reset

Violet trained a small, separate output head to translate frozen Qwen
context vectors into room rules. It matched 11 of 24 published
rules. Native retrieval from the same training instructions matched
17, contextual reset matched 16, and the supervised lexical control
matched 12. The pretrained readout fell short of all three registered
utility gates. [Frozen protocol](frozen-rule-head-protocol.md)

| Method | Correct | Wrong | Both correct on order-reversal pairs |
| --- | ---: | ---: | ---: |
| Native five-neighbor retrieval | 17/24 | 7 | 1/4 |
| Reset contextual blocks, pretrained embeddings | 16/24 | 8 | 2/4 |
| Lexical unigram/bigram head | 12/24 | 12 | 1/4 |
| Pretrained contextual features and rank-four head | 11/24 | 13 | 2/4 |
| Original Qwen with constrained letter choice | 3/24 | 21 | 0/4 |

## What the comparison establishes

The adapted readout gained 11 and lost three cases against the
original Qwen prompt. That diagnostic compares a supervised typed
interface with one prompted use of the original tied language head.
It leaves the original checkpoint's broader abilities open.

The pretrained arm gained five cases and lost 11 against native
retrieval, gained three and lost eight against reset, and gained
three and lost four against the lexical head. Both contextual
readouts solved two opposite-order pairs. With pretrained token
embeddings common to both, this run gives no demonstrated benefit
from the pretrained contextual blocks for this rank-four readout.

## Execution and split

The final cohort used 318 training commands and 24 held commands in
12 groups from CleanUp World. The training deck contained the
published formula on all 24 held cases. Groups were held intact, and 34 instructions
were excluded in groups sharing templates with any of the 72
previously scored instructions. The first enrollment had overlaps
and was superseded before candidates ran. Conservative normalization
can leave paraphrase relationships. The held panel contains 11
avoidance and 13 sequence cases. Those are the only evaluated families
here. All five methods proposed a formula for every case.

The candidate phase took 64.82 seconds and used 2.85 GB peak worker
memory on four physical CPU cores. Each fitted head occupied
14,888 bytes. Checkpoint files were mounted read-only. The native
retrieval route was replayed independently, and formula predictions
were graded by exact equivalence to the source annotation over
four Boolean room predicates using Spot 2.16.3. FabricO11y records
2343–2345 bind corrected enrollment, the candidate seal and grading.
Record 2342 preserves the superseded enrollment.

## Decision

Keep native retrieval as the reference and keep the frozen readout
as an experimental adapter. The current cohort gives no reason to
replace native retrieval or scale this same adapter to a larger
donor. Reopen a new checkpoint trial for a specific missing
capability, with a task where its native objective is relevant and
a fresh exact endpoint. [Machine-readable evidence](frozen-rule-head-result.json)
