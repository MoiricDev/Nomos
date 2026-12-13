# Replay preserved old skills while Violet learned new digits

On the fixed class-incremental MNIST panel, keeping a uniform random
sample across all lessons led the unadjusted final comparison. It
recognized **78.84%** of the eight older digits by class-mean accuracy,
compared with **23.09%** for a buffer keeping the most recent 400
examples. Both models still recognized over 92% of the newest digits.
The replay routes reduced forgetting substantially. Neither met the
registered limit of losing at most ten percentage points relative to
when each older digit was first learned. [Protocol](protocol.md)

| Model after the fifth lesson | First eight digits | Newest two digits | All ten digits | Mean old-class drop since acquisition |
|---|---:|---:|---:|---:|
| Frozen after first lesson | 24.96% | 0.00% | 19.97% | 0.00 points |
| Current examples only | 0.01% | 96.33% | 19.27% | 98.40 points |
| Most recent 400, FIFO | 23.09% | 92.79% | 37.03% | 72.16 points |
| Uniform random sample of 400 | 78.84% | 92.28% | 81.53% | 16.40 points |
| 400 samples balanced by digit | 77.55% | 92.74% | 80.59% | 17.63 points |

The frozen learner never acquired digits 2–9. Its zero forgetting
score reflects no change to the earlier checkpoint. The active
models had identical first-lesson weights and shared batch size,
number of updates and current data order through all five lessons.
Both random-memory routes exceeded the FIFO and frozen thresholds
in all five seeds. Both missed the retention threshold in every
seed. Equal counts per digit gave no registered improvement over
uniform replacement. Its old-class mean was 1.29 points lower.
The fixed-panel seed resampling interval was −2.41 to −0.06 points.

## Some old classes were recoverable from the same weights

The final training mixture used about four times as many appearances
of each new digit as of an individual older digit. Before correction,
75.3% of the uniform reservoir's wrong guesses on older digits were
predictions of one of the two newest digits. The follow-up changed
only the ten output biases with a fixed log-frequency correction
computed from recorded training counts. It kept the checkpoint's
features, retained examples and training unchanged.

| Same final weights through the feature layers | Older digits | Newest digits | All ten digits |
|---|---:|---:|---:|
| Uniform random sample | 78.84% → 88.54% | 92.28% → 75.91% | 81.53% → 86.01% |
| Equal per digit | 77.55% → 88.21% | 92.74% → 77.49% | 80.59% → 86.07% |

The correction recovered a substantial number of older digits.
It also brought the mean newest-digit score below the registered
80% threshold in both arms. This analysis was chosen after seeing
the primary scores and reused the same panel. It used no held
labels to set the correction. It supports a readout contribution
to forgetting, while leaving prospective prior-aware training
and the contribution of feature drift open.
[Frozen diagnostic](prior-diagnostic.md) · [Logit adjustment](https://arxiv.org/abs/2007.07314)

## Rollback and independent checks

Restoring the episode-two checkpoint in a fresh process and rerunning
episodes three through five reproduced all 60 serialized model and
memory states and 600,000 predicted labels byte for byte. The wrong
parent was rejected before emitting state. The independent grader
verified allowed exemplar provenance and occupancy for all 100
checkpoints, scored 1,000,000 sealed main predictions and matched
800 independently evaluated forward passes. A finite-difference
test checked gradients in both layers.

The 400-record memory occupied 80,400 bytes. Its checkpoint held
106,954 total bytes, including model parameters, seed, episode and
policy. On one physical i7-10750H core, the main fit and prediction
command took 12.32 seconds and peaked at 42.4 MB. The rollback
command took 7.84 seconds. This is a fixed-order, downsampled Split
MNIST test of a small classifier. Transfer to another class order,
larger models or operational crash recovery requires separate evidence.

[Machine-readable results](result.json) · [Published Split MNIST protocol](https://doi.org/10.1038/s42256-022-00568-3)

The primary source revision was `b5e3d6c70bd061d76363d897ce071483494fe23f`.
The unchanged checkpoints were reused for the diagnostic frozen at
`ee62b190a75e237aa5683cbcf3c41be5763bd096`. FabricO11y positions 2073–2080
were query-visible with complete coverage. The local evidence archive
at `/data/violet/x08-continual-replay/evidence.tar.gz` has 240 verified
members and 4,971,424 bytes. The SHA-256 is
`6e1dc71956b71696e3df77845aa69e76c0701a8ff659abe95ce83c3068712abd`.
