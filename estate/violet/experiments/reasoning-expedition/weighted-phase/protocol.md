# Does phase search help on dense signed cuts?

The earlier coloring comparison found that a phase initialization made
tabu slower without adding solved instances. This experiment changes
the workload to dense, weighted trade-offs and tests whether adapting
constraint penalties helps phase search more than it helps a discrete
search. The original signed integer objective scores all four arms.
[Prior solver evidence](../constraint-solver-review.md) ·
[Biq Mac release and reference optima](https://biqmac.aau.at/biqmaclib.pdf)

## Shared task and candidate arms

Assign one of two labels to every vertex. The score is the sum of
original weights on edges joining different labels. A weight of
+1 favors different labels. A weight of −1 favors equal labels.
Zero-weight edges have no effect. All complete label assignments
are feasible. The maximum score is given by the problem, so the
objective is to reach as high a score as possible under the deadline.

| Arm | Representation | Update |
| --- | --- | --- |
| Fixed phase | Continuous angles with two-slot locking | Fixed signed interaction weights |
| Adaptive phase | The same angle dynamics and projection | Adjust search penalties after progress stalls |
| Annealing | Binary labels with incremental flip gains | Temperature permits some score-decreasing moves |
| Adaptive discrete | Binary labels with incremental gains | Adjust search penalties on local stalls |

The two adaptive arms use the same bounded increase and decay for
unsatisfied and satisfied edge preferences. They use mechanism-specific
trigger points. All arms retain the best candidate under the original
weights. The phase arms choose a discrete cut by angular projection
and include its cost in their budget. No arm receives a common
postprocessor. Each trial sees only its graph, method parameters, seed
and budget. It receives no reference optimum.
[Adaptive local search precedent](https://cs.uwaterloo.ca/~dtompkin/papers/cp02-saps.pdf)

## Tuning and evaluation

Use the ten published 80-vertex `pm1d` graphs for tuning. Try three
frozen configurations per arm at two paired seeds and a 200 ms
deadline. For each arm choose the variant with the most optimum hits,
then the smallest sum of integer gaps, then the lowest variant ID.
Use score zero for gap ranking when a trial misses the deadline.

Freeze the chosen variants before releasing the ten 100-vertex
graphs. Run eight paired seeds per graph for each arm at a one-second
deadline. Use one physical CPU core and rotate arm order. The wall
measurement includes sandbox launch, input parsing, search, output
readback and exact rescoring from the original edge list. Use the same
25 ms reserve for every arm. An overrun retains its score and witness
for audit, with no hit credit. Use the published optimum for scoring
after sealing the output.

Replay the recorded effort for all four arms on the first and last
evaluation graph at the first evaluation seed. The replay uses a
larger wall allowance and must reproduce the assignment, score and
completed steps exactly. Wall-time restarts themselves are subject
to runtime scheduling.

As a separate reference, use a one-second cold Z3 MaxSAT run per
held graph with the Boolean preferences encoded as equal-weight
soft constraints. Global label symmetry permits fixing the first
vertex. Retain the solver status and independently score complete
assignments, including incumbents available at timeout. The reference
gets one run per graph and has no role in variant selection.

## Decision

Compare optimum hits and signed objective gaps. The graph is the
independent unit. Report seed-level totals descriptively and compute
the paired exact sign test over graph-level hit counts, with ties
reported separately. Advancement requires at least eight additional
hits out of 80 against every other frozen heuristic. A claim of
consistent direction requires one-sided exact sign `p < 0.05`.
Failure of either condition ends this version before a GPU port.
A passing result still needs replication on a distinct generator.
