# Can a planner choose a better repair?

The grammar editor had the highest verified score on this panel. Giving the
planner two editor-supplied candidates helped it beat its own search of all nine
completions. The planner still lost to the grammar editor and to a table-based
selector using the same two candidates. Retain the grammar editor for this
workload. [Frozen protocol](repair-handoff-protocol.md) · [Result data](repair-handoff-result.json)

| Route | Verified success | Mean of five component p95 estimates |
| --- | ---: | ---: |
| Grammar editor | 44.00% | 13.49 µs |
| Masked editor | 31.56% | 39.30 µs |
| Transition table on all nine | 34.59% | 51.84 µs |
| Latent planner on all nine | 28.58% | 201.36 µs |
| Transition table on the shortlist | 38.32% | 45.56 µs |
| Latent planner on the shortlist | 37.22% | 195.69 µs |
| Best verified choice on the shortlist | 51.42% | — |
| Best verified choice among all nine | 91.79% | — |

The two editors proposed identical repairs in 262 of 615 paired case runs.
Across the five seeds, the latent selector improved 42 case results over direct
grammar and worsened 75. Compared with grammar alone, its overall success was
6.78 percentage points lower. The paired seed-resampling 95% interval was
[−8.38, −5.38]. Compared with the table on the same shortlist, it was
1.10 points lower, with an interval of [−2.46, −0.15].

There are two distinct performance gaps. The best verified choice from all nine
completions scored 40.37 points above the best verified choice from the
shortlist. Improving the selector alone would leave that gap. On the same
shortlist, the best checked choice was also 14.21 points above the planner.
These ceilings come from the independent checker and are unavailable to the
actual selector.

## Measurement and replay

The panel reuses 123 structured action-program repairs and five fit seeds from
the original model comparison. For each case, one fixed repair earns the
fraction of compatible hidden starts on which it reaches the goal. The table
reports the same equal-weight partition and horizon aggregate for every arm.
All 615 cases per measured route stayed within the one-millisecond component
deadline. The latency column averages each seed's 95th percentile. Component
clocks include one checker call and both proposal costs for a hybrid.
Model fitting, process startup, transport
and shortlist assembly outside the ranker are outside the timed interval.
Measurements use one bounded physical core on an Intel Core i7-10750H CPU.

All 30 frozen files replayed with exact non-timing contents, including 2,460
predictions. The original planning entry point also replayed all 697 table
predictions from the archived comparison with identical choices and score
vectors. It continued to reject the new shortlist field. The candidate run
used revision `835976fc58b70eb1a322b26daead37cdf8f4ce41`. Build, candidate,
independent score, replay and compatibility receipts were read back in signed
FabricO11y records 2081–2085.

The diagnostic reused an already scored cohort. Both original standalones
missed their advancement gates. This handoff scored below the incumbent on that
cohort and missed its own comparison against the cheaper selector.
