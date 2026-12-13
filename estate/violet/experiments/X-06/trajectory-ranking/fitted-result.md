# Fitted controls leave room for better path ranking

Three statistical rankers received exactly the same visible histories,
anonymous short probes, and frozen future options. The training pool
contained 2,880 trajectories from the three component rules. The combined
rule was absent from training. Short probe inputs fell into two classes
across all four scoring rules. The offline worker therefore ran two
distinct inputs, each with 38,448 queries and 82,102 options.
[Frozen protocol](fitted-control-protocol.md) · [Model definitions](fitted-interface.md)

| Realized trials | Edge | History | Hidden Markov | Public library and probes | Active-law oracle |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ordinary, matched impossible, 7,567 | 3,175 | 6,272 | 6,558 | 7,133 | 7,493 |
| Combined rule, all 23,328 | 4,427 | 4,953 | 5,097 | 5,875 | 5,911 |

The hidden Markov fit won both fitted comparisons. The public four-rule
reference led it by 7.60 points on the ordinary panel and 3.34 points on
the combined-rule census. Both exceed the prespecified three-point
development screening margin. The combined-rule gate is especially
demanding. A gain of three points over the frozen HMM needs at least 700
additional verified trials. The gap to the oracle given the active rule
is 814 trials. The public-library reference knows the catalog of four
rules. The fitted models received visible traces for their three training
rules and the anonymous probes. This census admits the next development
comparison without measuring learning or transfer under a genuinely
unseen mechanism.

The Rust 1.100.0 forward and expected-count test passed against an
explicit latent-path enumeration. On one physical CPU core, the two
candidate process invocations took 0.815 seconds total, including fitting
and output serialization. The enclosing candidate and grading workers
took 3.770 and 4.205 seconds, respectively. These measurements use the
small visible state and the frozen local fixture.

An independent replay reconstructed every projected input byte,
validated both compressed forecasts, and matched all method counts in all
four scoring rules and both strata. Candidate and scoring receipts are
query-visible at FabricO11y positions 2095 and 2096.
[Input commitment](fitted-inputs.json) · [Candidate receipt](fitted-candidate-receipt.json) · [Exact result](fitted-result.json)

Independent score replay SHA-256
`914d572676c487c45a88f9586b0cdb345661e3b1f38177826b56af427d522f5a`.
Independent input byte replay SHA-256
`0fb73707a2975f7f0d93930649f3550216699e5e6877e652c170861b52554e1a`.
