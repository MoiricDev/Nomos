# Can a small replay buffer keep Violet from forgetting old classes?

Use the public Split MNIST class-incremental setting. Present digits in
five consecutive pairs, 0/1 through 8/9. Use one ten-class head throughout.
The model receives image pixels without a task identity or a per-task
logit mask. This is a bounded adaptation of the published benchmark.
It uses fixed class order, a smaller training split and 2×2 average
pooling. These choices make a repeated one-core run practical. The
complete 10,000-image official test split is a separate regression
projection. Eight of its images were previously used in a local X-29
pilot. [Benchmark design](https://doi.org/10.1038/s42256-022-00568-3) · [Experience replay](https://arxiv.org/abs/1811.11682)

Pin the four compressed CVDF files to the X-29 manifest. Select 1,024
training images per digit by a fixed SHA-256 order of official
training row indices. Sort the two classes of each episode together
using a separate hash domain. Round the 2×2 pixel average half up,
and scale the resulting 196 values by 255. Never give a fit process
future episodes, evaluation rows or evaluation labels.

## Controls

Use a 6,634-parameter classifier with a 32-unit ReLU layer and ten
logits. Use shared initial states in seeds 11, 29, 47, 67 and 89.
Run two shuffled passes over the 2,048 new training images per
episode. Apply plain SGD at 0.08 on mean softmax cross-entropy. Each
of 128 updates uses 32 current examples and 32 supplemental draws
with replacement. Current order is matched across arms. Initialization,
shuffle, supplemental draws and memory retention use separate
deterministic streams keyed by seed and episode.

- **Frozen.** Train through episode one and keep those weights.
- **Current examples only.** Fill all supplemental draws from current
  data and keep no buffer.
- **Recent examples, FIFO.** Sample uniformly from the previous
  committed buffer. After the episode, keep the last 400 rows of
  the current stream in stream order. The episode is larger than
  the cap, so it necessarily replaces the entire preceding FIFO.
- **Uniform reservoir.** Sample uniformly from its committed buffer.
  After training, use standard reservoir replacement on each
  incoming record across all episodes, with one chance per record.
- **Balanced reservoir.** Sample uniformly from its committed
  buffer. Keep equal counts per observed label where possible.
  When the number of classes grows, subsample old reservoirs and
  newly observed labels to `400 / observed_classes`, with one
  extra slot for the lowest labels up to the remainder. The
  older reservoirs are never expanded, and every earlier sample
  had equal inclusion probability within its label.

An empty memory uses extra draws from the current episode, so the
four adaptive routes have identical initial weights after episode
one. Current examples and replay update counts are matched among
the adaptive routes. The frozen model is a no-adaptation reference.
The cap applies to committed retained examples. A record is a digit
label, official row identifier and pooled image, 201 bytes. Separately
record parameters, temporary working memory and wall time.

## Decision and rollback

Evaluate every checkpoint on the same image-only test projection,
and seal all predictions before the independent reader uses labels.
Report class-mean accuracy for all seen classes after each episode, the
first eight classes at the end, and the newest two at the end. For
each of the first eight labels subtract the final accuracy from its
accuracy when it was first learned. Average those differences as
the forgetting score. Score all ten output classes without masking.

For a route to pass the scoped decision, each seed must lose no more
than ten mean percentage points from acquisition, retain the first
eight digits at least five points better than FIFO, and exceed the
frozen model by at least twenty points on the last two digits with
at least 80% accuracy there. A distinct balanced-reservoir claim
requires at least a two-point average old-class gain over uniform
reservoir with a positive lower bound from paired seed resampling.
All comparisons use this fixed cohort and five fitted seeds.

Restore the exact serialized episode-two model and memory in fresh
processes. Reapply the previously admitted episode inputs and
require identical checkpoints, supplemental draw counts and
predictions at episodes three, four and five. Plain SGD has no
optimizer moments. Seed, episode number, policy and fixed algorithm
fully determine the new random streams and counters. Require the
wrong-parent control to fail before emitting a checkpoint. This
verifies deterministic rollback and recomputation for this learner.
The protocol supplies no measurement of crash-safe deployment or
adaptation on open-world tasks.
