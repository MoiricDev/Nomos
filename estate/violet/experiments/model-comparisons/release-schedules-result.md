# Parallel editing traded speed for reliability

The ranked grammar still led on the 123 structured action edits. It reached
44.00% weighted behavioral success. The original masked neural editor reached
31.56%. Filling both blanks in one call reached 31.43% and reduced the mean
of five per-seed p95 CPU times by 32% in the optimized build. On the 19
cases with changed dynamics, its score fell from 21.05% to 17.89%.
It lost overall in two paired fits. No learned route met the preregistered
correctness and latency criterion. [Protocol](release-schedules-protocol.md)

| Method | Overall success | Changed dynamics | Combined p95, µs | Model calls per edit |
|---|---:|---:|---:|---:|
| Ranked grammar | 44.00% | 36.84% | 7.8 | 0 |
| One at a time, highest confidence | 31.56% | 21.05% | 37.7 | 2.00 |
| Both blanks together | 31.43% | 17.89% | 25.5 | 1.00 |
| Independent clocks, most probable action | 31.37% | 18.95% | 45.4 | 2.44 |
| Confidence, matched counts, most probable action | 32.26% | 22.11% | 44.0 | 2.44 |
| Independent clocks, sampled action | 33.19% | 38.95% | 46.3 | 2.44 |
| Confidence, matched counts, sampled action | 34.12% | 35.79% | 45.2 | 2.44 |

Times include proposal and original sealed validation on one physical core
of an Intel i7-10750H, with warmed Rust 1.100.0 and Candle 0.11.1. All
4,305 timed candidates stayed within the common 1 ms deadline in both
build profiles and all were syntactically valid. The grammar and
the masked one-at-a-time route reproduced **all 1,230** historical GPU
proposals on CPU. Across a fresh development-profile rerun and the
optimized build, all **4,305** patches, release schedules and applicable
model-work counts replayed per run. All four tensors in each of the five
checkpoints matched exactly across profiles and replay.

## Why calls and accuracy moved

The independent-clock treatment with sampled actions improved the mean
by 1.62 points over the original masked route. Its paired seed-only
resampling interval on this fixed panel was −3.54 to +4.97 points. It
lost 8.22 points overall in seed 89 and scored worse under shift for that
seed. Sampling also helped the confidence-based route on average. Holding
call counts and category draws fixed, independent release scored 0.93
points below confidence release with sampled actions. The higher mean
under shift alone does not establish a reliable advantage for the order
in which blanks were filled.

Each blank receives an independent clock in one of three rounds. The
conditional reveal probabilities are (1/3,1/2,1) when three, two and one
round remain. A draw that assigns both blanks to the same round removes
any chance for one picked action to inform the other. This happened on
188 of 615 fitted queries. A round that releases nothing leaves the model
inputs and category draws unchanged. The measured clock schedules include
458 such evaluations per route. Skipping them would remove about 31% of
those evaluations without changing patches under the frozen rule. It
would take the mean from 2.44 to 1.69 calls. This is an exact work-count
deduction from the traces, with no new timing claim.

This comparison varies the decoding policy of a shared masked classifier.
Its evidence concerns two blanks, a fixed grammar and a previously scored
transition-world panel. A learned joint readout or a separately trained flow
model could capture different dependencies. These runs supply no GPU timing
for the new schedule or new generalization evidence. [Linear flow reference](https://arxiv.org/abs/2407.15595v2) · [Exact correlated-bit control](../capability-atlas/concepts/dfm-three-bit-result.md) · [Four-slot Rust repair](../X-18/edits/result.md)

## Evidence

The run used source revision `dabfdd0f13c6d5746ea4b5003575af86e090b7a9`.
The [numeric result](release-schedules-result.json) gives per-seed
scores, native clocks and identities. FabricO11y project journal positions
2061–2068 were independently query-visible with complete coverage.
The private archive at `/data/violet/x05-release-schedules/evidence.tar.gz`
contains 61 verified members including weights, predictions, validation
samples, build and worker receipts, and exact replay checks. The archive is
660,189 bytes, SHA-256
`22326b2a46d2fdd637ffe5cc3731a829f1393630ffc97267893b5a7aa3236d0b`.
The unchanged original sealed key remains in the source campaign.
