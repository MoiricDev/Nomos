# X-06 paired neural trajectory scorers

Build with Rust 1.100.0 using `cargo build --locked --release --bin neural`.
The `neural` executable reads one JSON object from standard input using
the [fitted-control input schema](fitted-interface.md). It writes one
JSON object with `rows` in query order and a `metadata` object describing
the checkpoint and optimizer. Each row contains `id`, `energy`, and
`autoregressive`. Each scorer returns its top option ID, or JSON `null`
when the supplied options are empty. Input order breaks exact score ties.

## Shared model

Both scorers use the same 444-parameter architecture. A trainable
categorical start vector initializes 12 hidden units through
`tanh`. For each action, an action-specific affine map of the current
hidden state produces one raw logit per visible level. After observing
the next level, the state update applies `tanh` to the sum of a shared
recurrent affine map, an action vector, and a next-level vector.
Every prefix is conditioned from its own observed reset start.
The model inputs are categorical actions and visible observations.
Query and option IDs are used for output lookup.

For any fixed prefix and action word, let `S(y)` be the sum of the raw
logits selected by a continuation `y`. The energy is `-S(y)`. The
energy arm minimizes `logsumexp(S(z)) - S(y)` over all `4^h` visible
continuations `z`, for each training horizon `h = 1, 2, 3`. The
partition covers the full categorical alphabet at each step before any
goal or proposal filter. An exact shared-prefix tree computes the
partition and its gradient. At query time the action word and prefix are
shared by all options, so the energy scorer can rank by `S(y)` directly.

The autoregressive arm minimizes the sum of the corresponding
per-transition negative log probabilities. Each step normalizes its
four logits and uses the observed next level to update the recurrent
state. At query time it sums the log probabilities of each complete
proposal. Both objectives use the same observed traces and conditioning
contexts. All partitions use a maximum-shifted log-sum-exp.

## Training and selection

Every reset trace contributes all contiguous windows of length one,
two, or three. Each window is conditioned on the preceding observations
in its own trace, and gradient flows through those observations and the
start vector. Reset duplicates contribute separate copies of their
windows. The training target is the observed continuation. Each
minibatch contains the same windows in the same order for both objectives.

Use the [fitted controls' training-only action-word split](fitted-interface.md#estimation).
Among the longest training words, hold out every trace whose base-three
action code is 1 modulo 5, using the digit order `raise`, `reverse`,
`take`. If either fold lacks transitions, use the pooled traces and
record that fallback. In the split phase, train through 48 epochs and
evaluate checkpoints after every eight epochs. Evaluate the normalized
likelihood of the last two transitions of each validation trace,
conditioning on its earlier history. Use all available transitions
for shorter traces. Select the same checkpoint epoch for both scorers
by the lowest mean of their two validation negative log likelihoods
per transition. The earliest checkpoint wins an exact tie.

Initialize both arms from one identical SplitMix64 draw, seed
`243f6a8885a308d3`. Start vectors, embeddings, and weight matrices have
uniform entries in `[-0.25, 0.25)`. Recurrent and emission biases start at
zero. Each phase uses seeded Fisher–Yates shuffling at each epoch and
begins with fresh Adam moments. Adam uses batches of 64 windows
including the final partial batch, β values 0.9 and 0.999, and epsilon
`1e-8`. Clip the gradient to Euclidean norm 5 after adding the penalty.
The batch objective averages the window negative log
likelihoods and adds the stated coefficient times half the squared
Euclidean distance to the penalty target.

| Phase | Epochs | Learning rate | Penalty | Shuffle seed |
| --- | ---: | ---: | --- | --- |
| Split training | 48 | 0.004 | 0.0001 toward zero | `13198a2e03707344` |
| Pooled refit from the paired checkpoint | 12 | 0.002 | 0.0001 toward zero | `a4093822299f31d0` |
| Anonymous short-probe update | 12 | 0.001 | 0.1 toward each arm's pooled fit | `082efa98ec4e6c89` |

Probe updates use the same window construction and loss as pooled
training. An empty probe window set skips this phase. Metadata records
the selected epoch, paired validation losses, and per-phase window and
update counts.

## Resource bounds and verification

The executable uses one process and one CPU thread. Its limits are
128 MiB of JSON, 4,096 training rows with at most four actions, 96 probes
with at most two actions, 100,000 queries, and 27 options of up to three
actions per query. Prefixes have at most four actions. The phases
together perform at most 34,620 minibatch updates per arm. The exact
energy tree has at most 21 emission nodes, standing for 64 complete
observation paths. Trees and gradients use fixed-size arrays. Execute the
public development comparison on the bounded worker with a two-hour
single-core campaign ceiling.

Run `cargo test --locked --bin neural` on the bounded worker to compare
both two-step gradients to centered finite differences through a
nonempty prefix. The tests also check the closed-form uniform partition
for horizons one through three and compare the three-step nonuniform
partition to direct enumeration.
