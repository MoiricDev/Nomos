# Can filling several blanks together improve executable edits?

Reuse the original structured editing campaign with 354 training examples,
123 previously scored evaluation queries, fixed seeds 11, 29, 47, 67 and 89,
and the original independent transition evaluator. A legal completion keeps
every immutable action and fills one to three blanks. The behavioral score
measures the fraction of hidden start states on which that completion reaches
the requested goal. Report the original equally weighted
partition-by-horizon mean, including a separate shifted-environment score.
The earlier held evaluation is an existing regression panel. It supplies no
fresh evidence about generalizing to a new task distribution.

Fit one original 2,739-parameter masked classifier per seed, with 32 epochs
and 48 training rows per update except the final batch. Freeze its four
weight and bias arrays. Each decoder then runs once per query using the same
checkpoint. Include the campaign's ranked grammar as a reference on the same
CPU. The grammar fits from only the original training examples.

- **One at a time.** Take the original highest-confidence action across every
  unresolved slot, then recompute predictions before choosing another.
- **All at once.** Predict the most probable action at every unresolved
  position from the same context and commit them together in one call.
- **Independent release.** Assign each blank independently to one of three
  uniform release rounds in advance. Given that a blank remains with
  (r) rounds left, its conditional release probability at this round
  is (1/r). This is the linear absorbing-mask calculation from the
  three-bit study and matches the posterior reveal probability in the Rust
  arithmetic study under the same grid. Use both most-probable actions
  and independent categorical draws from the model's distribution.
- **Confidence release, matched counts.** Use the same number of releases
  per round as the paired independent schedule. Choose that many slots in
  confidence order. Use the same two ways of choosing actions, including
  the same per-position uniform draws in the categorical condition.

Empty intermediate rounds still call the model. Stop after the last blank
has been filled. Calls count consecutive model evaluations and model rows
count how many blank positions were scored, including simultaneous rows in
the same call. When all blanks are released in one round, the two release-
order arms must produce identical patches at the same readout. This isolates
the generation policy for this classifier. It tests one linear absorbing-mask
path and the model's learned marginals, with no extra training for flow or
learned joint readout. [Discrete Flow Matching](https://arxiv.org/abs/2407.15595v2)

Time one warm predicted patch per query. Rotate each method's order within
the learned block. Include feature assembly, readout, commits and any
random clock setup for that method. Separately time one invocation of the
original sealed validation check per method and query, in rotated arm order.
Sum proposal and checker time, record p95 and treat errors or deadline
misses as failures under the historical 1 ms combined deadline. The sum
excludes interprocess transfer, sandbox startup, model fit and file handling.
Measure CPU first under the bounded one-physical-core worker. The qualified
GPU worker has a narrower admitted command contract for the original study
and does not admit this new sandboxed invocation.

The primary comparison is independently timed release with categorical
readout versus the original one-at-a-time masked decoder. The CPU
correctness–latency criterion requires every seed to retain correctness
overall and under shift, retain 1 ms success, emit no malformed patch and
reduce combined p95 by at least 10%. Report that same criterion for every
arm, plus variation across the five fitted seeds on this fixed panel.
Archive the checkpoint, predictions and validation clock under content
hashes. The trusted grader reads the key after the isolated candidate
has exited and its output is frozen.
