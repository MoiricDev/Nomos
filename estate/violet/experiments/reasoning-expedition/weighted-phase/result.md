# Fixed phase found strong cuts and adaptive phase lost ground

On ten dense signed Biq Mac graphs with 100 vertices, incremental
simulated annealing reached the published optimum on all 80 runs.
Fixed phase reached it on 66. The same phase schedule with changing
penalties reached it twice. Each method received eight paired seeds
per graph and a one-second deadline on one physical CPU core.
[Frozen protocol](protocol.md) · [Biq Mac reference values, table 7](https://biqmac.aau.at/biqmaclib.pdf)

| Method | Optimum hits out of 80 | Graphs with any hit | Mean gap in cut points |
| --- | ---: | ---: | ---: |
| Incremental annealing | 80 | 10 | 0 |
| Fixed phase | 66 | 10 | 0.3625 |
| Adaptive discrete | 57 | 10 | 0.5500 |
| Adaptive phase | 2 | 2 | 14.8750 |

A cut assigns every vertex to one of two sides. The score adds the
original signed weight of each edge crossing the cut. A one-point
gap means the returned cut scored one point below the published
optimum. Every candidate was independently scored using the original
edge weights. All 320 runs completed within the deadline.

## What the comparison isolates

Independent tuning on ten 80-vertex graphs selected variant 2 for
both phase methods. The evaluation therefore used the same
128-sweep cycles, quadratic locking ramp to 2.6, exact angular
projection every eight sweeps, and paired initialization. The
adaptive method raises a preference's working weight on an
unsatisfied edge and decays it on a satisfied edge after two
non-improving projections. The weights stay between their original
magnitude and three times that magnitude. The discrete adaptive
control uses the same increment, decay and limits, triggered by
discrete search stalls.

Adaptive phase had fewer optimum hits on all ten graphs against
each comparator. It fell short of fixed phase by 64 hits and
annealing by 78. The gate required at least eight additional hits
against each comparator. The preregistered one-sided sign test for
improvement returned 1.0 against each comparator.

The evaluation selected two runs in advance for a recorded-effort
diagnostic, the first and last graph at the first seed. At identical
completed sweep counts, fixed phase scored 340 versus 333 on
`pm1d_100.0` and 405 versus 393 on `pm1d_100.9`. This check was
registered before scoring and shows the disadvantage persisted beyond
any difference in completed sweeps for those two cases. Eight
recorded-effort replays reproduced the original assignments, scores
and counts exactly on the same CPU.

## Cost and disposition

Evaluation took 314.75 wall seconds for 320 isolated runs on an
i7-10750H at one physical core. Peak worker host memory was 24.0 MiB.
The deadline includes process launch, graph parsing and exact
rescoring in the host runner. These are deadline scores.

Z3 4.16.0 used the equivalent signed preferences in a separate
one-second MaxSAT comparison with one cold run per graph. It reported
`unknown` ten times and returned ten independently valid zero-score
cuts. The objective gap averaged 377.5 points at that deadline. The
published table supplies the optimum reference for all four search
arms. The timed Z3 result concerns this encoding and budget.

Keep annealing as the reference for this workload and retain fixed
phase as a useful approximation on these dense instances. This
adaptive penalty schedule ends at the development gate. The result
covers one generator, one deadline and the frozen implementations.
Other penalty rules, hard constraints, geometric objectives and GPU
costs remain outside this comparison.
[Reproducible measurement record](result.json)
