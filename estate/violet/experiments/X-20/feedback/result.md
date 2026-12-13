# X-20 · Remembering route costs between passes

Five passes with floating-point state, six-bit state or the exact integer reference each solved all 96 held five-edge pairs. Resetting the state after each pass solved none. Each pair includes a threshold decision that should switch after a one-unit change in the cost of the best route. Credit requires the correct decision and an optimal path on both cases. [Frozen protocol](protocol.md) · [Machine-readable result](result.json)

## Effects of state precision

Values show pairs fully solved, out of 96. The seed columns are separately fitted routes. The integer reference follows the same recurrence with the exact cost update.

| State carried between five passes | Seed 11 | Seed 23 | Seed 47 |
| --- | ---: | ---: | ---: |
| Floating point | 96 | 96 | 96 |
| Six bits | 96 | 96 | 96 |
| Eight bits | 96 | 96 | 91 |
| Four bits | 10 | 10 | 6 |
| Two bits | 1 | 1 | 1 |
| State reset before each pass | 0 | 0 | 0 |
| Exact integer reference | 96 | — | — |

One synchronous update can carry a cost across one edge. For five-edge routes, every arm scored zero with either one or three passes. On the separate 96 three-edge pairs, both floating point and six bits reached 96 on every seed at three passes and stayed there at five. Four-bit scores fell from 22, 22 and 21 pairs at three passes to 20, 20 and 18 at five. Extra steps can magnify the rounding error of a coarse representation.

Six bits cover 0–63 exactly. That grid fits the task's integer costs, with unreachable vertices represented separately. The two- and four-bit grids round intermediate costs to coarser values. Converting the same frozen float weights to six or eight bits preserved all 96 five-edge pairs on every seed. At two bits or four bits those unchanged weights solved zero or eight pairs respectively. An independently fitted eight-bit run missed five pairs. Its trace-trained counterpart missed two on the same seed. Supervision on intermediate costs did not improve floating-point or six-bit results, which were already at the ceiling. These comparisons favor retaining useful state with enough precision on this task. They give no measured advantage to continuous feedback over a competent discrete carrier.

## Verification and scope

The frozen corpus contains 576 graph roots and 1,152 cases. Each pair preserves topology, threshold and the full weight histogram. The custodian verified all case optima with independent path enumeration and integer dynamic programming. The held split contains 192 roots with shuffled graph labels. Its 96 five-edge roots span three topology strata and exceed the one- and three-edge training path lengths. The verifier checked all 70,656 prediction records against their graph and rejected missing paths for joint credit. Every record had the required edge-visit count of graph edges times passes.

The learned cell fits three affine coefficients inside a shortest-path recurrence. Each of its 30 fits used 600 central optimizer updates with identical case order for paired seeds. Fitting all modes and conditions took 0.316 seconds, and held projection took 0.062 seconds in separate isolated processes. The encompassing worker took 0.565 seconds on one physical CPU core and peaked at 81.8 MB. The equal-work comparison matches actual traversal loops and declared edge visits. The experiment does not measure an implementation that packs state into six bits on hardware. A fixed shortest-path recurrence on finite integer weights also leaves continuous hidden feedback in general-purpose models outside this result.

The first build exposed a generator lifetime issue. Review also caught a route with six edges in a five-edge fixture family. The corrected frozen revision passed formatting, both unit tests and Clippy before any scored data was generated. Fit and prediction bytes stayed frozen before independent grading. The retained evidence archive contains the exact generator outputs, custody projections, fits, predictions, grades and all terminal attempts. Signed FabricO11y rows 2046–2050 bind the build, sealing, inference and grading attempts. The archive is 616,266 bytes with SHA-256 `771a1c93ac14d460f031d9561b661824de2d0c790c268ed387dd1289a52b4beb`.
