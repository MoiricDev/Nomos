# X-18 · Testing diffusion on four-site Rust repair

Exact grammar search solved **103 of 144 held cases** and matched all six public examples on every case. Four-pass diffusion solved **10, 8 and 10** across three fits. Masked editing and left-to-right editing also produced few correct repairs. The held evidence supports using exact search for this small typed grammar. [Frozen protocol](protocol.md) · [Machine-readable result](result.json)

| Four-call comparison | Full behavioral matches across seeds 11, 23 and 47, of 144 each |
| --- | ---: |
| Diffusion training, posterior release | 10, 8, 10 |
| Diffusion training, confidence release | 10, 9, 9 |
| Ordinary masked training, posterior release | 15, 8, 8 |
| Ordinary masked training, confidence release | 12, 9, 8 |
| Strict left-to-right | 13, 8, 10 |
| Exact grammar search, no model calls | 103 |

Diffusion missed the preregistered quality gate against the strongest baseline. Its gap against grammar ranged from 93 to 95 repairs per fit. At one call, switching the reveal order on the same checkpoint changed zero programs across 576 development and held case–seed pairs for each of the two training objectives. At two calls, diffusion solved 12, 8 and 9 held cases. Additional passes and the choice of when to release different operators supplied no consistent lift over the matched learned controls.

## What the examples could decide

For 72 held cases, only one of the 32 legal patches could match all six observations. Exact search recovered all 72. On the other 72, six examples left two admissible programs in 24 cases, four in 36 cases and eight in 12 cases. Each admissible program has a different response somewhere on the complete 81-input grid. The grammar search's train-fitted tie-break chose the intended behavior in 31 of these 72 cases.

A post hoc diagnostic let diffusion influence only the choice among patches that already passed all six examples. It selected the nearest admissible patch by the number of changed operator choices, then used the same grammar prior to break ties. On ambiguous inputs it recovered 29, 33 and 29 cases out of 72, compared with 31 for the standalone grammar search. The 72 identifiable cases were all recovered by construction. This diagnostic applied the vetted typed grammar to the frozen patches, added a 32-way public filter, and used no new native timing or held-case retuning. It shows why constraining the search protects visible behavior. It provides no consistent gain from the learned tie-break.

The four-call diffusion route also recovered only 52–65 of the 384 examples used in its own fit. This training-only replay points to weak fit quality in the small numeric model alongside the held-family shift. The results identify an effective solver for this grammar and limit claims about the particular learned routes. Released code-diffusion models and open-ended Rust repair are outside this experiment.

## Verification and cost

The candidate emitted one typed patch per route and used zero hidden feedback. Custody checked 32 distinct complete behaviors per original fixture, compiled 744 distinct targets and proposed Rust variants from the 192 development and test cases, and independently matched all 60,264 native outputs to the arithmetic interpreter. The 8,832 decoded proposals kept immutable source fixed and used only legal slots. The frozen prediction streams stayed separate from the native answer keys.

Nine fits of 2,330 parameters took 0.436 seconds on one physical CPU core. The encompassing fit and inference worker took 0.867 seconds and peaked at 47.8 MB. Every individual proposal was below the 20 ms ceiling. In the fixed-order diagnostic clock, held proposal medians were 1.26 microseconds for grammar and 6.00 microseconds for four-call diffusion. Native compilation and verification took 1.01 seconds as a shared batch. These boundary timings establish neither per-patch native latency nor an end-to-end latency claim.

Three build attempts stopped at an array type or a Rust 1.100 lint. The corrected committed program passed formatting, Clippy and all three tests, including a finite-difference check of the training gradient, before generating cases or fitting. The signed FabricO11y attempts are rows 2052–2059. The private compressed bundle binds the original fixtures, fits, predictions, timing, native outputs, independent score, diagnostic and all terminal receipts. The archive is 523,154 bytes and hashes to `07b776f7bd53df082881961447b653b9836006c85fa48ca09c93ce259db15770`.
