# A composite architecture for Violet

Violet should ask what would count as an answer before it chooses a model. A maze illustrates the difference. Breadth-first search found a shortest path on all 12 Maze-Hard cases and reproduced zero of the 12 published grids. The fourth HRM refinement reproduced nine. A caller asking for a route to the exit and a researcher asking for a benchmark's particular drawing are requesting different work. [Maze proposals and independently graded paths](../capability-atlas/composition/README.md)

## The core and the shell

```text
             Goal + available checks
                       |
             Pure Rust routing policy
                /         |        \
        checked task    advice     open (reason)
              |           |
        propose or solve  rank a pair or forecast a state
              |           |
        independent check observation to the caller
              |
        checked result or open case
```

The core's common language is small. A goal names the objective and output format. An inference request carries the case ID and a typed payload. A proposal is something the caller can check. An observation carries its native meaning, such as an ordering or a future-state embedding. The caller can use that observation in a later decision whose endpoint it declares separately. The weights and each model's internal representation stay with the adapter.

The existing core emits ready inference and test requests and accepts completed observations. The shell owns files, processes, model loading, device placement and FabricO11y reporting. For a batch it can submit compatible cases together, return replies in any order, and let the core rejoin them by case ID. Independent effects expose opportunities for concurrency. The host's measured resource limits decide which ones run together. [Core and host contracts](interoperability.md) · [Worker limits](../../research/workstation.md)

## Initial routing policy

| What the caller needs | Delegate and return type | Why it earns this role |
|---|---|---|
| Any shortest maze path | Breadth-first search supplies a grid. Check legality and shortest distance. | 12/12 met the requested property. [Maze panel](../capability-atlas/composition/README.md) |
| The published maze grid | HRM supplies its fourth refinement. Compare it with the independently held reference. Without the reference the sketch returns an open case. | HRM reached 9/12. Selecting by EBR energy alone reached 5/12. The constraint rule followed by EBR also reached 9/12. [Same-candidate comparison](../capability-atlas/composition/README.md) |
| A complete Rust function | Qwen supplies a whole definition as a research candidate. The shell compiles it in isolation and runs behavioral assertions. Body-only requests currently stay open. | In the supplemental whole-definition replay 2/8 passed. The registered body evaluator passed 0/8 for both Qwen and Open-dCoder. [Generation and grader](../capability-atlas/rust-generation/README.md) |
| An audited choice between two Rust operators | The existing coordinator sends the same case to Qwen and Open-dCoder. A distinct evaluator tests every proposed choice, including agreement. | On 37 previously used functions, the models agreed on two failing repairs. Open-dCoder alone passed 35/37 and is the standalone comparison for the cost of a second call. [Operator review](../composite/operator-critic/decision.md) |
| An ordering of two supplied Sudoku candidates | CRAM returns a preferred index. To accept a board as a solution a downstream checker must examine the original clues and the board constraints. | 16/16 correct orderings with coupling; the fixed tie rule selected 7/16 after zeroing it. This experiment measured a ranker with candidates supplied. [Structured panel](../capability-atlas/structured/README.md) |
| A near-term PushT state forecast | LeWM, a joint-embedding world model, returns a 192-number vector for a supplied action history. An action-taking controller would be a separate consumer. | It beat persistence on 24/24 episodes and reduced mean squared error by 89.07%. Whether an action moves the block toward a goal is a different endpoint. [Latent and simulator evidence](../capability-atlas/decision.md) |

For a typed action-completion rule, use a native witness checker before
asking for a learned review. The proposed observation carries the
requested action, prior and resulting state, and the independently
replayed completion flag as distinct fields. Hold when the evidence
leaves conflicting candidates or when the declared scope cannot be
checked. In the Taxi development test a certificate-enabled checker
accepted all 24 decisions, while adding the learned review as a veto
accepted four. This qualifies the checked route for that typed menu.
In the warehouse language-to-formula follow-up, both models compiled
seven of eight shared instructions, with seven bounded reference
matches from Luna Low and one from Qwen. The core needs separate
evidence for an executable draft and for its intended meaning.
[Matched Taxi decision evidence](../reasoning-expedition/constraint-grounding/temporal/taxi-review-result.md)
· [Warehouse rule translation](../reasoning-expedition/constraint-grounding/temporal/lifted-result.md)

Where the environment publishes an authoritative action catalog, route
recognized phrases to a deterministic scan and keep every compatible
action and object binding. On the closed warehouse release the scanner
recovered all 1,608 marked occurrences in whole instructions. Seventeen
bindings remained ambiguous. The original trace pairs resolved 15 of
them with the reference temporal formula supplied. A set of candidates
can travel through the core until a later check supplies scoped evidence
for one binding. [Warehouse catalog binding](../reasoning-expedition/constraint-grounding/temporal/binding-result.md)

The whole-instruction comparison found 0/8 strict bounded matches
for Luna with the catalog alone and 2/8 with Violet's action markings.
One composed match chose an ambiguous object. An exact post-grade
substitution of declared role names recovered all 11 format failures
and yielded 3/8 and 5/8 unambiguous bounded matches respectively.
Accept canonical action spelling at the adapter boundary when the
draft's own binding resolves it exactly. Keep one parser and evaluator
for both spellings. Require independent evidence for ambiguous objects
and for the rule's temporal scope. Three admitted drafts passed both
published traces and still had a distinguishing history.
The same three disagreed when the bounded histories allowed all
subsets of tracked actions at each state.
[Whole-instruction comparison](../reasoning-expedition/constraint-grounding/temporal/composition-result.md)

On a fresh paired panel with the same native spelling adapter in both
arms, adding phrase markings and compatible bindings raised complete
unambiguous rule matches from 7/20 to 13/20. Full temporal equivalence
preserved the counts, and the same ambiguity policy held all four
ambiguous cases in each arm. The scanner supplies typed candidates
for a verified catalog. The model turns the marked instruction into a
rule proposal. An independent checker evaluates behavior and the
coordinator retains unresolved bindings.
[Fresh comparison](../reasoning-expedition/constraint-grounding/temporal/composition-fresh-result.md)

The independent CleanUp World transfer screen found 11/24 exact
matches for unmarked Luna Low, 13/24 for marked Luna Low, and 13/24
for native retrieval. The marked model and retrieval each solved
eight cases the other missed. Accepting every agreement between the
two model prompts would have committed three wrong rules among 12
accepted. The coordinator should treat proposer agreement as
evidence to inspect and require a separate verification route.
[CleanUp World transfer](../reasoning-expedition/constraint-grounding/temporal/cleanup-transfer-result.md)

On a new CleanUp split, formula-only and trace-only review each
matched 18/24 source rules, against 17/24 for native retrieval. The
admitted proposals jointly covered at most 20/24, below the 21/24
needed for the selection gate. Separating histories remain useful
for exposing disagreement. Expanding the cases a proposer can
solve is a separate requirement for improving composite coverage.
[Arbitration and candidate headroom](../reasoning-expedition/constraint-grounding/temporal/cleanup-arbitration-result.md)

The candidate space remains open. NCM can propose summaries for a source-support checker. In the eight-article audit both readers found 0/8 NCM summaries fully supported and 8/8 lead sentences supported. An evidence-grounded summarization route therefore has an extractive baseline. CODI and Coconut can be tested as reasoning proposers, GPT-2 and Mamba as sequence models, and Edit Flow as an editor. They have different native objectives. The checkpoint map links each measured effect to a tensor, an intervention where available and a limitation. Hosted Luna Low stays a separately measured autoregressive comparison. [Grounding audit](../capability-atlas/grounding/result.md) · [Capability and weight map](../capability-atlas/README.md) · [Hosted baseline](../capability-atlas/provider/result.md)

## Run the sketch

The edition-2024 example uses the existing Rust 1.100.0 crate. From the Violet repository root, these commands use its bounded CPU worker and locked dependencies.

```sh
survey=/data/violet/public-models/module-survey-01
sketch=(flock "$survey/cpu.lock" workflow/run-cpu -- env CARGO_TARGET_DIR="$survey/core/target" cargo +1.100.0 run --offline --locked --manifest-path experiments/intelligence-modules/core/Cargo.toml --example composite)
"${sketch[@]}"
```

The default run replays two published Maze-Hard grade columns, the registered and supplemental Rust generation grades, and the public add-function example. For the latter it feeds both frozen model choices to the actual coordinator, checks that it requests independent evidence and reproduces the archived decision. Replaying a grade reuses the original grader's determination. The example does not load weights, recompile historical candidates or produce a fresh benchmark score.

The pure planner also accepts a single JSON goal, for example `{"goal":"maze","objective":"published_grid","reference_available":false}`. To feed this through the bounded worker, use a file because the worker manages the subprocess input. Build with the command above and pass a private JSON file as below.

```sh
flock "$survey/cpu.lock" workflow/run-cpu -- sh -c 'exec "$1" plan < "$2"' sh \
  "$survey/core/target/debug/examples/composite" /path/to/goal.json
```

`rank-pair` and `forecast` take one JSON exchange with `request`, `producer` and `reply` fields. The request and reply use the existing module wire format. The example validates producer, request ID and payloads before returning an observation. The host must associate the exchange with the process it actually invoked. The maze, Rust, ranking and forecast types live in the [pure policy](core/examples/composite/policy.rs). The [example shell](core/examples/composite/main.rs) contains the archive reader and replay.

## What would justify a bigger composite?

Measure a new route against its strongest standalone delegate and its simplest competent control on the same unseen cases. Count checked successes, unresolved cases, wrong acceptances, elapsed time and peak memory. For coding, freeze the required source form and token budget before generation. For world-model planning, score progress toward held-out physical goals under actions the planner chooses. A route earns a permanent place when it delivers more checked solutions at the same budget, or the same solutions more cheaply. [Atlas decision and remaining experiments](../capability-atlas/decision.md)
