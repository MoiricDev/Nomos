# A checked handoff for experimental constraint solvers

The two strongest changes are an independent check of what Violet understood
and a fast discrete reduction before invoking any approximate solver.
The evidence supports a role for phase dynamics as a bounded candidate
generator. Its contribution still needs to beat a strong discrete
control at the same cost and objective.

## Check what the constraints mean

A constraint intermediate representation (CIR) is a typed account of what
must hold, what the system may optimize, and which parts of the source
support each rule. Freeze variable identities, types, units, domains,
initial state, permissions, and objectives before comparing interpretations.
Structural diffs help locate a suspicious rule. Semantic comparison
queries what behavior actually differs under the same declared domain.
Two equivalent formulas may have entirely different graph structure.

Independent examples are evidence for particular inputs. Give the
examples their own source spans and native observations. If there are
two independently compiled predicates on a shared domain, ask an exact
solver for a witness in either direction of disagreement. Project away
private helper variables before the comparison and restrict the query
to reachable inputs. An example-only channel supports checks at its
labeled points. With relational specifications, one accepted outcome
can coexist with other allowed outcomes. A minimal witness
requires a registered cost and deterministic tie order, with evidence
that no smaller witness exists. For example, the interpretations
`distance < 10` and `distance <= 10` differ at distance 10. Check the
original code or environment for that input. Where there is no
authority, ask a targeted question and preserve the ambiguity. Shared
omissions need independent spec-derived tests or source validation.
[Bounded translation validation in Alive2](https://users.cs.utah.edu/~regehr/alive2-pldi21.pdf)

The Unicode 18 boundary screen qualified a real shared-omission control.
Two copies of the stale Indic rule agree on the complete finite test
domain, yet the published break markers contradict ten of their
predictions. The direct current Rust rule agrees on all 3,053 offsets.
Use independent point evidence when validating a new interpretation.
The local model review exposed a probe coverage limit. Both reviewers
caught the one wrong draft visible at their fixed two points. Ranking
points by disagreement among the compiled candidates made eight of
nine wrong drafts detectable with the same budget. The native source
check correctly held all nine on the full finite domain. On the ranked
points, independent review caught six wrong drafts and self-review
caught two. Independent review also held all five correct drafts,
and both reviewers committed on the unresolved profile control.
[Unicode grounding result](constraint-grounding/result.md)
· [Model review and witness selection](constraint-grounding/model-result.md)

The warehouse VLTL benchmark gives a separate example. Both executable
operator interpretations reproduce all 1,952 released judgments.
An exhaustive one-state comparison distinguishes them on two of eight
valuations. A benchmark can verify execution under declared semantics
while leaving a particular semantic change invisible.
[Warehouse trace results](constraint-grounding/temporal/result.md)

The existing Violet lifecycle binds exact proposal and verifier effects
to content hashes and distinguishes pass, failure, and unknown. In one
reuse of native Rust checks it reproduced 24 verdicts and 12 selections
from the stateless route. The fresh video transfer arm admitted zero
claims, so the effect of successful fresh grounding remains unmeasured.
This supports reusing the orchestration boundary for a trial.
[Violet lifecycle and transfer results](../X-32/result.md)

## Bound what phase dynamics can promise

For an uncapped update `dλ/dt = η V(z)` with `η > 0`, every finite
equilibrium of the complete `(z, λ)` state has zero measured violation.
This necessary condition does not guarantee any equilibrium is reached,
that the phase variables move, or that the discrete projection is valid.
For a two-color edge in Tesseract, place both angles at zero. Every
weighted sine of the phase difference is zero, and so is the locking
force. Increasing the edge weight cannot move those phases. The
rounded assignment remains invalid as tension grows. A finite ceiling
for the tension makes it possible for the complete state to stop there.
An uncapped tension increases over any interval with positive integrated
violation, so repeated phases alone cannot establish that the complete
state is cycling. A useful trigger is repetition in the rounded conflict
set while independently checked progress stalls. Compare a localized
kick to an equal-cost random kick or restart. The relaxed equation
`x + y = 1` also permits `(0.5, 0.5)`, which can round to two identical
bits under a common tie rule. Track the projection to discrete variables
even when the continuous residual is zero.
[Tesseract run](../../../metron/reliability/tesseract-constraints/REPORT.md) · [Continuous SAT dynamics](https://arxiv.org/abs/1208.0526) · [Oscillator injection locking](https://arxiv.org/abs/1903.07163)

Report continuous residual and discrete hard violations separately.
Use thresholding plus exact verification to establish valid witnesses.
For weighted optimization preserve the original soft costs. For example,
a soft request for `x=true` with cost 2 and a request for `x=false`
with cost 1 cannot both be satisfied, and the optimum pays cost 1.
Increasing the failing soft constraint's multiplier indefinitely can
change the optimization problem. A solver may report its best valid
candidate and bound. Optimality or infeasibility requires a checked
certificate or exhaustive verification in the declared scope.
[Public MaxSAT benchmarks and tracks](https://maxsat-evaluations.github.io/)

## Route using a real cost comparison

Metron already accepts typed CNF for Varisat and a linear integer
fragment for Z3. Its adapters check positive assignments. The tested
interfaces return typed solver verdicts without publishing proof-checked
portable conflict clauses or a weighted optimization contract. Tesseract
already has graph-coloring, phase relaxation and CUDA batching evidence.
It is an appropriate location for a new phase heuristic trial.

Pre-reduce hard constraints and lift the final assignment to the
original problem. Return closure cases early. On a forced chain,
profiling, moving data and worker launches are extra work after the
baseline has finished. If a discrete proof establishes that a base
formula `H` is inconsistent under `a` and `b` together, the reusable
consequence is the clause `¬a ∨ ¬b` under `H`. Keep the clause's
scope, source revision and mapping to the original variables. A checked
clause may constrain the exact solver. A finite continuous penalty
offers search guidance and can still be crossed. Under three assumptions,
a checked clause `¬a ∨ ¬b ∨ ¬c` excludes `111` and can permit `110`.
Blind conversion to pairwise repulsion can penalize that allowed state.
Partitioning across a
separator requires preserving every shared constraint and objective
term. Start with a whole residual problem and exact checks. Density,
approximate width and spectral features may help predict cost. They are
empirical routing inputs. A sparse grid can have growing treewidth and
a clique of equality constraints can collapse cheaply. On the same cycle
of binary variables, requiring equality or inequality on each edge gives
a satisfiable instance for even parity of inequalities and an
unsatisfiable instance for odd parity. The unsigned graph is identical,
and both options survive local arc consistency.

The pinned Tesseract graph-coloring run found 63 of 64 valid both for
tabu and for phase-initialized tabu, at CPU medians of 0.039 and
0.824 ms respectively. Phase alone found four. In the largest reported
queen batch the GPU made that phase kernel about 6.1 times faster and
returned the same zero valid witnesses. A candidate generator and a
GPU kernel need independent quality and cost tests.

## Stage the next comparison

First use a small set of executable source specifications and private
boundary mutations. Compare one lowering, a language-model self-check,
and separately sourced boundary probes with semantic
disagreement. Freeze the authority per case and include shared omissions,
irrelevant structural changes, strict-versus-inclusive boundaries, and
inputs whose intended meaning is genuinely unresolved. Measure incorrect
rules admitted, correct rules deferred, oracle calls, and total time.

Separately, start solver testing with canonical instances and common
pre-reduction. Keep the pinned DIMACS coloring cohort for historical
regression. Use a fresh published coloring set and a hard/soft MaxSAT
set for claims specific to those objectives. Include unit-propagation
chains and easy closure controls. Freeze development and held splits
by instance family, and use the same budgets and independent verifiers.
For coloring compare discrete tabu, the fixed phase implementation,
the same phase update with tension, and a tuned local-search control.
Compare phase and cheap initialization at the same tabu budget.
For a weighted task use a strong weighted solver and objective-specific
local search. Keep cycle kicks and tensor rank changes as separate
treatments with their own budget and invariant checks. Collect time to
first independently valid solution, objective at a common deadline,
open proof cases, end-to-end cold and warm times, and measured memory.
Failure to improve a frozen quality–time frontier leaves the existing
discrete path in place.

### Dense weighted-objective test

The proposed dense soft-constraint benefit calls for a weighted objective.
Biq Mac publishes dense signed `pm1d` Max-Cut families with
99% edge density and tabulated reference optima. Use its ten 80-vertex
graphs for tuning and its ten 100-vertex
graphs for a frozen development comparison. Run eight paired restarts
per graph on one physical CPU core with one second per restart from
parsing through independent rescoring. Compare fixed phase, adaptive
phase, tuned incremental annealing or tabu, and discrete adaptive
constraint weighting. Use the same post-repair allowance if one is
included. A timed exact optimizer supplies a separate cost comparison.
Discrete adaptive weighting controls for the possibility that changing
penalties accounts for a gain attributed to phase. Its SAT precedent
motivates the control. The weighted task still scores the original
integer weights on every complete assignment.
[Biq Mac release](https://biqmac.aau.at/biqmaclib.html) ·
[Reference optima, table 7](https://biqmac.aau.at/biqmaclib.pdf) ·
[Discrete dynamic local search](https://cs.uwaterloo.ca/~dtompkin/papers/cp02-saps.pdf)

Measure benchmark-optimum hits at the deadline with the graph as the
unit and report objective gap as a secondary measure. A prospective
advance requires at least ten percentage points of gain over each
frozen heuristic control. For a claim of consistency, compare paired
per-graph hit rates with a one-sided exact sign test and report ties.
The CPU comparison is complete. Annealing reached the reference
optimum in 80 of 80 evaluation runs, fixed phase in 66, adaptive
discrete search in 57, and adaptive phase in two. With the same tuned
phase schedule the adaptive arm trailed fixed phase on all ten graphs.
The advancement gate closes this penalty schedule at development.
[Protocol](weighted-phase/protocol.md) · [Independent results](weighted-phase/result.md)

## A candidate for the original pairwise integration study

The X-13 plan names CEGAR-to-Metron assurance as one of three
directed handoffs. Its dependency rules require a pass or a
reasoned waiver for each edge. X-09 scoped verification, X-11
guarded reconciliation, and X-12 scoped admission have completed
comparisons. The learned planner, masked editor, and scoped
telemetry treatments in X-03, X-04 and X-10 missed promotion.
The witness-guided repair proposal consumes none of those three
treatments. A prospective waiver for this pair can preserve their
negative results and the requirements for other pairs.
[Original plan and gate](../../source/Post-AR%20Experiment%20Plan.md)

The pairwise study remains open. The X-09 runner certifies
four fixed claims on released transition worlds. X-12
matched its same-information scoped script, and X-32's native
durable and stateless routes reproduced the same decisions. The
two-system advantage has yet to be measured on a common workload.
[Scoped checks](../X-09/README.md) ·
[Admission comparison](../X-12/result.md) ·
[Lifecycle comparison](../X-32/result.md)

Use the X-18 finite Rust repair grammar for a development screen.
Each root has 32 authorized patches and 81 finite input pairs.
The earlier exact grammar baseline resolved 31 of 72 ambiguous
held roots from six public examples and a training-only prior.
Keep those results as historical calibration. Freeze disjoint
guard families and qualify a new read-only finite checker
independently before using them. The checker returns a scoped
full-grid proof or the first mismatching input and expected
value. Its output binds the task, candidate, checked domain,
revision, and verifier. A receipt never carries authority to
change the grant.
[Rust repair protocol](../X-18/edits/protocol.md) ·
[Earlier ambiguity results](../X-18/edits/result.md)

Give the paired mechanism and each standalone the same authorized
grammar, examples, prior, checker, and two-call ceiling. Use the
strong scoped script with grammar ordering and witness replay,
and a conventional counterexample-guided search with a witness
cache and the same neutral admission. In the coupled arm, Metron
uses CEGAR evidence to reject inconsistent patches. Its proposed
next query minimizes the worst-case number of surviving patches
across possible verifier replies computed from public candidate
behaviors. Ablate the witness values while preserving verdict
and provenance, and repeat the resulting adaptive queries under
the same budgets. Measure end-to-end time and compute, including
checking, orchestration and transport. A flat implementation of
the same query rule measures the cost of the handoff.

The held promotion condition is at least five absolute points
more independently compiled, correct and authorized repairs than
each standalone, with a positive paired lower bound across
families, zero new authority violations, and independent replay.
Development should stop before held testing on saturation, a tie
with the strongest conventional selector at equal or lower cost,
or a gain that survives without witness evidence. Bound the
initial one-core candidate and independent replay to 15 minutes
each. The independently replayed development screen found that
both witness policies selected all 100 hypothetical truths and
certified the same 75. The standalone saturated the selection
endpoint, closing this route before held integration. A
different X-13 route would need a discriminating workload,
constituent qualification and any recorded pair-specific waivers.
[Development screen](../X-13/witness-headroom/result.md)

## Same-information control for the assurance handoff

Crossing ambiguous repairs with simulated revision, scope and expiry
faults can test conformance. It leaves the proposed search comparison
tied when the strongest standalone can apply the same admission rule,
certificate cache and next-query policy. Starting from the same
transcript, it chooses the same first query. A matching deterministic
reply leaves the same transcript for the next query, so the two
routes continue to agree through the call cap. The condition applies
when both routes have identical information, policy and tie rules.
Different interfaces can still affect failure containment or the
cost of checking an obligation.

Keep this pair waiting for a qualified mechanism or a separately
measurable fault model that differentiates the handoff from a
same-information standalone. The X-30 localization and tracking
comparison concerns image evidence and tests a different capability.
