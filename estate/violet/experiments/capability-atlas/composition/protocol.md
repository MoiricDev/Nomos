# Maze-Hard refinement and energy ranking

This probe tests a shared representation between HRM's recursive reasoner and
EBR's energy ranker. Both released dataset builders use the Sapient Maze-Hard
test split and encode a 30×30 grid in row-major order, with 0 for padding and
1–5 for `# SGo`. HRM uses blank puzzle identifier 0. Both checkpoints receive
the original puzzle and neither receives an answer. The interface is a complete
900-token candidate grid. It preserves each HRM argmax output, including extra,
missing, or misplaced path cells and corrupt background tokens.

Use zero-based official test rows **128–139 inclusive**, with no filtering,
replacement, transformations, or outcome-dependent selection. Pin
`sapientinc/maze-30x30-hard-1k` at
`549754de3d67eebe57b6b22c7d226b9412d55b07`, `test.csv` SHA-256
`5120d52088fb3f8036e62e90103808a79ba58847d8601f9451f40991b0903a62`.
Use HRM checkpoint revision `0091ad91ff3f32b3562a5ac25a9bd06ad9154b2e`
and EBR checkpoint revision `da0172a51409281079094bb5f6d19b5bdc1c44bb`.

1. For each puzzle, retain the four argmax grids after updates 1, 2, 3, and 4
   of one HRM trajectory, in update order. Use single-board CPU float32 with
   the four-update evaluation cap. The release cap is 16.
2. Score exactly those four grids with EBR, in the same order. Embed them
   at native label mixing coefficient 1 with one fresh state shared by all
   four grids of each puzzle, checkpoint seed and EMA, and no descent. Demand
   exact decoder round-trip of all 900 tokens before accepting any scores.
   A round-trip failure blocks the ranking experiment and leaves the frozen
   HRM grids available for diagnosis.
3. Freeze the following selections before opening answer targets.

| Selection | Decision rule |
|---|---|
| HRM only | Choose update 4. |
| EBR only | Choose the minimum EBR energy among the four proposals, breaking exact ties by earlier update. |
| Constraint rule | Choose the latest proposal that preserves the board and whose marked cells plus endpoints induce one simple four-neighbor path. Abstain when none qualify. |
| Constraint rule + EBR | Rank the same structurally eligible proposals by minimum energy, breaking exact ties by later update. Abstain when none qualify. |
| Standalone breadth-first search | Return one shortest path directly from the original puzzle. Explore up, left, right, down in that order. |

The primary endpoint is full-grid exact equality to the public answer on all
12 official cases. Report the paired wins and losses versus HRM update 4 and the
constraint rule, the ceiling among the same four proposals, and counts for
each update and each selection. A second checker independently verifies exact
grid equality and shortest-path validity with an independent distance search.
Report identical proposals, legal distinct choices and exact-differing choices.
For positive evidence of incremental value from EBR, the gated selection must
gain exact wins net of losses over both HRM update 4 and the structural rule.
Even if this criterion passes, the cohort supports a scoped experiment only.
Keep divergent outcomes, abstentions, and failures. Do not change the sign,
the schedule, the candidates, the cohort, the rule or the endpoint after scoring.
