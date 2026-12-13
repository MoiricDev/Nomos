# Three-bit discrete-flow analytical control: result

Protocol freeze: commit `1aef8c169b8d37f7ccbfecec4edeab5925f89e48`
(`study/capability-atlas-concepts-protocol`), before scores were generated.
The bounded worker ran the same three source files from that Jujutsu commit;
its launcher receipt records Git base `07d5a41a7e1fa1e21b131a2079f2f91b0dd9905d`
and this local uncommitted-input SHA-256 set:

* `dfm_three_bit.py`: `a6f4dd4f16e1774fb45f9aa3b301e0f9d2bb0323f7a1a52192e914a762ab8925`
* `dfm-three-bit-protocol.md`: `4589426075e06b8cd8df38da91dcab319eef2c61a216127b12b6b222829a5565`

## Result

Both exact enumeration routes agreed on all 15 cases. Probability mass stayed
exactly one after every transition, every final state had all three bits
revealed, and the independent target was reproduced exactly at every schedule.
For the two correlated controls, total variation (TV) from the target fell as
steps increased, but remained positive at 16 steps:

| Target law | 1 step | 2 steps | 4 steps | 8 steps | 16 steps |
|---|---:|---:|---:|---:|---:|
| Independent | 0 | 0 | 0 | 0 | 0 |
| Parity tilt | 0.300000 | 0.187500 | 0.103125 | 0.053906 | 0.027539 |
| Three-way tilt | 0.150000 | 0.077500 | 0.039375 | 0.019844 | 0.009961 |

This supports the frozen, narrow conclusion: simultaneous coordinate reveals
under exact oracle marginals create a finite-step correlated-endpoint bias in
these three-bit laws; more steps reduce, but do not eliminate, it at the tested
budgets. It does not establish behavior of learned denoisers, editing quality,
or whether flow beats masked or AR models on a benchmark. X-05 remains waiting.

## Reproduction artifacts

Raw exact fractions: `/data/violet/public-models/capability-atlas-01/concepts/dfm-three-bit-v1/result.json`

Worker receipt: `/data/violet/public-models/capability-atlas-01/concepts/dfm-three-bit-v1/analytical.worker.json`

The receipt passed under policy `fedora-shared-v3`, with 0.514 s elapsed,
15,818,752-byte peak memory, zero OOM events and no CUDA visibility. The pinned
reference is [Discrete Flow Matching, equations 12 and 24](https://arxiv.org/abs/2407.15595).
