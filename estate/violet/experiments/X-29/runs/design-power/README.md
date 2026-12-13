# Power of a single sign comparison

The design preflight at `b695f01fb4362aa2fb7c576bbc5706ee030ecc80` evaluates 24 assumptions about the independent cluster count, tie rate and conditional chance of winning. These exact calculations use no candidate predictions. The Rust program also verifies three analytic cases, including the impossibility of rejecting with five unanimous nonties at the first Holm cutoff. The worker compiled the frozen program under Rust 1.100.0, ran it and parsed the seven public development examples successfully. [Calculation](../../design-power.rs) · [Full table](power.csv) · [Worker receipt](worker.json)

| Independent clusters | Power at 25% ties and 70% wins among nonties | Power at 10% ties and 80% wins among nonties |
|---:|---:|---:|
| 10 | 7.0% | 23.0% |
| 16 | 13.3% | 45.6% |
| 21 | 20.7% | 66.2% |
| 30 | 32.8% | 83.9% |
| 60 | 68.1% | 99.4% |
| 64 | 71.7% | 99.7% |

Each number is the probability that one comparison passes the first Holm cutoff of .05/3 under the stated assumptions. The cutoff may be less stringent at later steps. Ten CLadder topology clusters, sixteen ConceptARC groups, twenty-one COGS constructions and thirty ScienceWorld templates have limited sensitivity at moderate discordance. Duplicate histories can further reduce independent roots. An observed five-point effect, the other required comparisons and valid mechanism controls are separate gates. A nonsignificant result on a small panel gives little evidence of equivalence. A larger replication would need an independent prospective design.
