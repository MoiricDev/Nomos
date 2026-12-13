# H1 local development, 20 November 2026

Native development scores use complete-task exact matches for ConceptARC and
released answer equality for COGS and CoGenT. Each native row shows the complete
denominator per arm. The lossless projections lead to identical cell scores.

| Native development input | Flat off | Flat on | Structured off | Structured on | General control |
|---|---:|---:|---:|---:|---:|
| ConceptARC, 16 task roots (48 grids) | 0/16 | 0/16 | 0/16 | 0/16 | 0/16 |
| COGS, official development split | 82/84 | 72/84 | 82/84 | 72/84 | 82/84 |
| CoGenT raw pixels, valA | 3/8 | 2/8 | 3/8 | 2/8 | 4/8 |
| CoGenT raw pixels, valB | 2/8 | 2/8 | 2/8 | 2/8 | 3/8 |
| CoGenT oracle scene, valA | 4/8 | 8/8 | 4/8 | 8/8 | 5/8 |
| CoGenT oracle scene, valB | 4/8 | 8/8 | 4/8 | 8/8 | 5/8 |

The enabled ConceptARC search abstained on all 16 official tasks. Each direct
control returned 2 of 48 individual grids exactly. The enabled search passed the
generated changed-rule pair. The COGS engine abstained on 12 canonical passive
sentences with a recipient and passed the generated active/passive and
argument-role swap probes. Its direct template control scored 82/84 on the
in-distribution split. The CoGenT executor answered 7 of 16 raw questions and
had an invalid execution on the other nine. Its oracle-scene path answered all
16 and passed 16/16 source/synonym and changed-count pairs. The raw path answered
both exactly on 4/16 source/synonym pairs and 8/16 changed-count pairs.
These are visible development and generated results with distinct strata.

The 349 source and transformed cases produced 1,745 attempted decisions.
There were 1,536 submitted answers, 173 explicit abstentions and 36 invalid
program executions. The maximum request was 3,028 bytes and the maximum
submission was 1,674 bytes. The median candidate time including startup was
9.332 ms. The full worker took 157.317 s with 32,731,136 bytes aggregate peak
memory. The [recorded results](results.json) retain validity, per-group
denominators and paired comparisons.

| Artifact | Immutable identity |
|---|---|
| Candidate, fit, runner and scorer revision | `5db58001a864b649429a1caea1781f1129331b12` |
| Built executable SHA-256 | `b1a43b96455ca71f115d130ccc10f0f737f24df41b24ea72a24a02f784e09bbe` |
| COGS training artifact SHA-256 | `6c9dd2faae297fb45e5a19b23b3eb1ad94bea6de07661c916962aa5d95f72307` |
| Public requests SHA-256 | `6fc4f53f5b2f9380e4078bbc743745aa038e60d1bf4dfacb848483cb22535b7f` |
| Private development key SHA-256 | `c7ed245dee3ca508ffb00d89c988f8419fabe29dabe73d1789657de6d6ff47ac` |
| Frozen predictions SHA-256 | `ad5f036a8188b3c15b4e9047da253ad0560a9cd04ba278e7d038b9907318f6f3` |
| Worker receipt SHA-256 | `4dbc8ff7e548998861a6b92fc354ef60ce54a8255e5f76cf18ad91c692f578b2` |
| Scorer SHA-256 | `a59da8efeaddf1a56b165a3622944f92219c153ed45af8bd5be0bcd0f66bfd64` |
| Graded summary SHA-256 | `6bb94e60390164d49ee52e12018c6d7a0f9d1d5de331e00dd2a660bd748a2593` |

The private stage is `/data/violet/x29-runs/h1`. Worker receipts use
`worker-build-r1.json`, `worker-prep-r1.json` and `worker-dev-r1.json`.
The native development outcomes support narrower rule execution assuming
CoGenT scene annotations. They do not establish transfer on raw images or
adoption of the cross-task rule engine.

## Replay and independently scored hosted development

The bounded replay reproduced all 1,745 prediction records byte for byte.
Its receipt SHA-256 is
`98ea9955e415468b000bd9942a3c7735ceb52fdaf3ca85673f952bec673b7bff`.
A separate scorer reproduced all 1,745 per-item correctness decisions
including the controls. The independent aggregate SHA-256 is
`32191a3feae0f9b558ea762c6a3ccb1eddf0c664723614da7e12ee4c02f75e8e`.
The flat and structured arms also emitted equal status, prediction and program
payloads on all 698 matched pairs under the two operator conditions.

The 16 approved hosted Codex Luna Low development calls received the original
flat source evidence. The eight CoGenT calls received original image bytes.
The [independent hosted score](hosted-results.json) keeps every approved call
in its denominator.

| Matched public development subset | Luna Low exact | Luna Low accepted output | Local off exact | Local on exact | Local general exact |
|---|---:|---:|---:|---:|---:|
| ConceptARC | 0/4 | 2/4 | 0/4 | 0/4 | 0/4 |
| COGS | 0/4 | 3/4 | 4/4 | 2/4 | 4/4 |
| CoGenT raw pixels | 7/8 | 8/8 | 1/8 | 0/8 | 3/8 |

The public hosted projection digest is
`2122e6f9a1a0f6628f581bbbb11d1731fdfc3028043b2f2544d64cde400e11a2`.
The score digest is
`ae3effc8f884459a2b3357774675f018964afa9d6f15fb575c6e207cc5c94df0`.
COGS accepted-format counts use nonempty submissions. These matched
development pairs characterize the exact public subset and format contract. Scored official confirmation remains a separate decision.
