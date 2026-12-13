# CPU development checks for recurrent dynamics

These checks use public development inputs. Each comparison has eight units.
They measure behavior of a pinned implementation under one narrow condition.
Do not rank architectures across tasks, characterize training exposure from
the public split labels, or interpret this check as independent confirmation.

## CTM Maze Large

Use SakanaAI/ctm-maze-large revision `dbe870b6f78b04288c65084c9c2ed5d221a362ae`
and the official implementation at `4a6c9c3a7fb5dc4bca6381cc7883a3b9252c6466`.
Use the first eight byte-lexicographic PNG paths under
`mazes 2/large/test/0/` in the author's archive. The named large test split
has 39×39 pixels. Replace the blue route with white before serialization
and scale to [0,1], as in the upstream large-model example. The model gets
only these visible pixels. Seal the independently decoded colored path before
execution. Compare the most-certain tick under the checkpoint's full 75-tick
budget with the first tick of that same trace. Exact route equality compares
the first 100 action slots, padding shorter references with Wait. Breadth-first search on
visible pixels gives the shortest-route reference and checks whether the
candidate reaches the goal without wall crossings in the minimum number of
steps. Report the two metrics and the count reachable within 100 moves.
Incremental ticks help here only if
the full trace wins on more mazes than it loses. This is a within-checkpoint
comparison of output checkpoints, without a separate early-exit cost estimate.

## RWKV-4 Pile

Use official RWKV/rwkv-4-169m-pile revision
`46bdc280eb97b6141d5d51a935e0c4870ecaefcc`, with PyTorch and the Rwkv
implementation from Transformers 4.51.3. Use the first row in each of the
first eight distinct WikiText-2 raw test articles with at least 97 tokens.
Recognize article titles with exactly one leading/trailing equals sign. Use
64 prefix tokens, hold the following 32 suffix tokens fixed, and seal the
97th token. Compare state carried from the prefix against resetting before
the suffix. Both execute the prefix pass. Retain an unchunked pass as a
state-transfer numerical control. Report exact top-1 and mean target negative
log probability. Report carried-versus-unchunked maximum logit difference
and top-1 agreement. A mean NLL benefit with per-item wins exceeding losses
supports useful context on this cohort. Treat cache transfer as verified
numerically only if maximum absolute logit difference is at most 0.001 and
all top-1 tokens match.

## RWKV-7 Goose and Mamba-2

Use BlinkDL's RWKV-7 World 0.1B version 2.8 checkpoint, revision
`e91868890ca0e97ffdda999e8a2e4fa8f0cfed30` in RWKV/RWKV7-Goose-World-PTH.
Run the author's `rwkv` package 0.8.32 with CPU float32 and CUDA disabled.
Use its World vocabulary and the same public-row selection rule as RWKV-4.
Apply the same carry/reset/full outcomes within this checkpoint.

Use the State Spaces Mamba-2 130M release at
`3a5aea0c25d0fb43cc360e2c2aac82c26e3eed49` and the official GPT-NeoX
tokenizer revision `c292233c833e336628618a88a648727eb3dff0a7`. Load the
complete source state dict strictly into Transformers 4.51.3's native
Mamba-2 CPU path with the embedding-name translation and source config.
Keep recurrent cache state for incremental decoding and reset it for
the comparison. Execute the suffix one token at a time in both conditions,
following the CPU cache API. Use the same metrics and parity threshold.
Each checkpoint comparison uses each model's own fixed, documented vocabulary.

## xLSTM matrix memory

Use NX-AI's 164.11M scaling checkpoint trained for 3.67B tokens, run ID
`i5dhe6am` at revision `2ce74c14add515517ae6a32d3ae80cc766f62c03`.
Use NX-AI's xLSTM-7B tokenizer revision `9dc507bd0939cf372a4a4f667335651d8e49dddb`
and the upstream CPU fallback mLSTM in Transformers 4.57.6, with the authors'
config translation and strict state-dict loading. Prepend BOS to the prefix,
to the unchunked sequence and to the reset suffix. Use the same paired
next-token metric and cache parity rubric.

## CfC and LTC

Run the authors' PyTorch cells from `raminmh/CfC` at
`3ebaa0307a280c5a9ee8261fdf733ad9bd5636ad` on a prescribed scalar pure-leak
special case. These hand-set coefficients specify one ODE and constitute
no trained checkpoint. Set equilibrium 0.75, state 0.375, conductance 1
and capacitance 0.5, disconnect other conductances, and use physical durations
1, 1.125, 1.25, 1.5, 2, 3, 4, 8. The independently scored analytical solution
is `0.75 - 0.375 * exp(-2 * duration)`. The upstream CfC minimal mode receives
duration directly with constant ff1=0.5, w_tau=1.5 and A=0.75. For LTC, pass
`duration - 1` because this upstream solver adds a unit offset. Compare the
native float64 elapsed-time values against a same-cell fixed-duration control,
and report absolute error for six and 96 LTC unfolds. The closed-form claim
for this case requires 1e-12 maximum absolute CfC error. The solver refinement
qualifies if 96 unfolds are at least as accurate as six for all eight points.
This check covers one linear limit, leaving learned and nonlinear behavior open.

## Execution

Register immutable code, staged data, scorer and model SHA-256 identities
before inference. Use one serial lock and the Violet CPU worker. Separately
namespace candidate execution, mount only its projection and public runtime,
and freeze its output before running the grader. Development caps are four
physical CPU cores, 180 seconds inference per checkpoint and 30 seconds per
grading command. Retain terminal receipts, raw stdout, logs and Fabric records.

## Compatibility follow-up and short Mamba-2 check

The original results have their own immutable revision and worker receipts.
For the CTM retry, load the complete checkpoint directly into the upstream
PyTorch module with `strict=True`. Verify each of the four integer index
tensors against the instantiated `first-last` buffers before loading. The
released left and right copies are equal and represent the same ranges as
the upstream slices. This avoids the safetensors alias-filter behavior.
For mLSTM, use the published Transformers 5.15.0 native CPU runtime. It fixes
the tensor call in 4.57.6 with the published reshape and preserves the
existing forward and cache interface. Select the three CPU kernel names
documented by NX-AI. Both retries retain original cases, metrics and caps.

The 180-second Mamba-2 run on eight 96-token units reached its cap. Use a
separate short CPU check with the first two distinct articles from that
published selection rule. Use the first 16 tokens as prefix, following
eight as suffix, and the 25th for scoring. Keep the same state-carry,
reset and unchunked calculations and the same maximum absolute 0.001
logit delta and all-argmax parity rubric. Run with four physical cores and
the same 180-second cap. This check can establish short-context execution
and state behavior for two units. The original timeout remains the
result for the longer workload.
