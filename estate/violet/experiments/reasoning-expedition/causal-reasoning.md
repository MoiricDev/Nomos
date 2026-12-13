# H2 — Causal reasoning with a matched symbolic solver

Preregistered study design. The [decision charter](decision-charter.md) defines the shared budgets and acceptance rules. The [source inventory](source-pins.md) identifies the public inputs.

## Claim and estimand

Test whether explicit causal inference improves correct causal answers on intervention and counterfactual questions, and whether any gain survives neutral variable names, counterintuitive mechanisms, and held-out graph families. Rung 1 is a positive control and is reported, but the adoption gates are Rungs 2 and 3 separately, per charter. The primary native unit is a question nested in its underlying story/model cluster. Scores are reported by rung, query type, graph family, story and answer label; an overall gain cannot mask a failure on either required higher rung.

## Public source and label audit

Use [CLadder v1 author code/data](https://github.com/causalNLP/cladder), pinned as specified in [source-pins.md](source-pins.md), and the official `cladder-v1-q-balanced.json` plus metadata model artifact. The author README’s recommended model prompt has three visible inputs: natural-language `background` selected by `model_id`, `given_info`, and `question`. Include that background because omitting it removes edge/variable meaning. Do not expose `model_id` or any other metadata field itself, answer, reasoning, rung/query label, graph/story ID, groundtruth, or full model parameters. Although the evaluator uses metadata to select the visible background, the metadata file contains enough information to reconstruct the model and must never enter the candidate prompt. The source describes 10,112 yes/no questions with 5,056 answers in each class. This public source may have been seen during pretraining; fresh generated families are the contamination-resistant check. The exact official archive filename is `cladder-v1-q-balanced.json` (not the README’s omitted-`q` rendering); the source README's statistics render the shorter name.

The dataset’s three rungs and native query types are:

| Rung | Meaning | CLadder query types |
|---|---|---|
| 1 — association / observation | Infer observational distributions or associations from the stated model; no intervention is asserted. | correlation, marginal distribution, explaining away |
| 2 — intervention / action | Evaluate effects under `do(X=x)` or adjustment/collider conditions, breaking incoming arrows to the intervened variable. | average treatment effect, backdoor adjustment set, collider bias |
| 3 — counterfactual | Condition on observed evidence, abduct the same SCM exogenous state (or posterior over possible disturbances), intervene in that same unit/world, then predict the alternative outcome. | effect on treated, natural direct/indirect effect, deterministic counterfactual |

Rung categories follow the repository table. Use the generator/paper’s structural causal model semantics for the reference implementation; plain correlation, commonsense associations, or observational conditioning are not a valid solver for rungs 2–3.

## Four matched arms

Run the flat/structured × symbolic inference off/on crossing with identical allowed inputs, model identity, call budget and scoring. The enabled/disabled contrast is the same causal operator over the same candidate-parsed evidence; freeze the operator grammar, expression language, executor version, search limits, and disabled-arm capabilities before evaluation:

| Prompt representation | Symbolic inference off | Symbolic inference on |
|---|---|---|
| Flat | Original prose `given_info` and question; model returns yes/no plus optional explanation. | Same prose; model emits a parseable graph/query/estimand record, and the matched causal engine computes the answer. |
| Structured | Lossless typed serialization of only the public prose facts and question; direct yes/no answer. | Same typed record; same schema and causal engine as flat+on. |

The structured view may expose variable names, stated edges, values and query wording only when entailed by visible background, `given_info`, and question. It may not include `graph_id`, `model_id`, answer, reasoning, rung/query labels, groundtruth, or an answer-equivalent metadata table. The solver implementation must be fixed, deterministic, independently checked on non-evaluation SCMs, with documented semantics and exact mapping from candidate-emitted variables/estimand to engine. A malformed/underspecified candidate record scores wrong and is never repaired using gold metadata. Report solver coverage and execution errors.

The flat+symbolic arm is a genuine extraction-plus-inference path: its graph/query comes from the model’s parse of prose, not from the dataset oracle. The structured+symbolic arm isolates downstream inference only if its schema contains no answer label and is constructed mechanically from visible prose. Report that distinction.

## Frozen sample frame, controls, extensions

- **Public panel:** cover all 10 graph topologies, up to four fresh story/model roots per topology, and one question from each available rung for each root (≤120 decisions). Independent custodian selects before outcomes under the charter’s secret keyed order. The ten graph-topology families are independent inference clusters; the up-to-four story/model roots within a topology are repeated subsamples and are aggregated within that topology before the sign test. Questions across rungs on one story/model root are dependent; preserve matched rungs and score separately while counting the root once within its topology cluster. Keep all available rungs on a selected root; report missing-rung reasons without substitution. A two-graph panel is too small for the required sign test.
- **Fresh family holdout:** separately generate new story/graph families with an independent sealed seed, balanced across the ten topology classes and all three rungs where the pinned generator permits. Freeze generator/config and family exclusions before gold outputs are opened. Label these as new conditions, never as official CLadder. The public panel is finite and samples the ten graph topologies × at most four story/model roots; it is not the full 10,112-question split, and does not include every story or parameter variant. Public IDs are not an adequate unseen split because the full dataset is public.
- **Counter-controls:** (1) majority/answer-prior baseline and a shuffled-question control; (2) label-balanced yes/no scoring; (3) a simple association-only solver expected to fail where intervention/counterfactual semantics matter; (4) a matched causal engine supplied the correct graph/query as an upper-bound diagnostic only, not part of the main comparison; (5) candidate parse replay into the same engine, separating parse errors from inference errors.
- **Fresh extensions:** using the public generator and an independently sealed seed, generate graphs and query instances under (a) nonsense variable names, (b) anti-commonsense variable assignments, (c) counterintuitive mechanism strengths, (d) edge reversals / confounder additions, and (e) answer-flipped minimal changes. Record seeds and a private gold manifest; do not inspect these keys until model outputs are frozen. Keep official source score and generated-extension score separate. These conditions target shortcut reliance; they do not replace formal correctness tests.

## Correctness and wrong-acceptance probes

In addition to ordinary yes/no accuracy, include paired minimal cases where an answer changes only if the correct causal operation is applied. Examples: observational `P(Y|X)` versus `P(Y|do(X))`; a backdoor path opened/closed by one edge; a counterfactual queried for the same observed unit versus a fresh population intervention. Each pair is keyed by a fixed SCM and expected value from the reference engine. Define whole-pair success as **both** member answers correct in the expected pattern; single-item accuracy cannot pass a pair. For renaming, require invariant yes/no output under a bijective name-only transformation. For each intervention/counterfactual change pair, require exact expected answer on both the original and changed SCM; for fresh held-out graph families, use the charter’s cluster score and practical threshold against the paired control. These are deterministic validity gates in addition to the charter’s registered directional test. These probes catch wrong acceptance: a plausible well-formed answer or accepted unsupported graph/query is still incorrect if its estimand or value is wrong. Score unsupported/inconsistent premises as the source groundtruth specifies, never as “probably yes.”

## Metrics and failure paths

Primary outcome is yes/no accuracy, oriented to `[0,1]`, on source questions. Report rung and query-type accuracies, graph-family cluster performance, answer balance, calibration if probabilities are emitted, and (symbolic arms) parse-valid fraction, engine execution rate and end-to-end accuracy. Never score only solver-covered examples. For generated numeric/functional intermediate estimates, report exact end-answer accuracy as primary; numeric error is diagnostic only unless a future charter explicitly makes it a gate.

Counts for the official balanced source (verify against frozen manifest): rung 1 comprises correlation 1,422; marginal 1,580; explaining away 158. Rung 2 comprises ATE 1,422; backdoor adjustment 1,580; collider bias 158. Rung 3 comprises ETT 1,264; NDE 316; NIE 790; deterministic counterfactual 1,422. The exact source table is in the author README. A mismatch in any count blocks scoring pending artifact reconciliation.

Primary comparison is the enabled causal operator versus the operator-disabled candidate on the same legal parsed evidence, plus the fixed competent control and matched hosted Codex Luna Low; freeze exact implementations/configurations before labels open. No answer, malformed output, wrong variable mapping, missing assumptions, unsupported query, solver crash, call timeout or budget exhaustion counts as incorrect in the primary denominator; keep failure classes in logs. Any answer/metadata leak invalidates the affected run. Preflight sample call totals and UTF-8 payloads against the charter before opening any fresh holdout key. If the hosted model, full artifact, or pinned engine cannot be obtained, mark the relevant contrast pending rather than substitute a different model, guessed key, or synthetic proxy.

## Hosted model identity and sources

If available under matched access, send only the three official public model inputs: the selected natural-language background, `given_info`, and question (or a mechanically derived lossless structure of those same facts), with the chartered **Codex Luna Low** configuration. Do not send answer, reasoning, groundtruth, query/rung labels, model metadata, oracle graph parameters, held-out key, or another arm’s output. Freeze model/config, prompt/parser, solver commit, data hashes and per-call usage. Inaccessible/unmatched hosted inputs leave that contrast pending.

Primary references:

- [CLadder author repository and dataset README](https://github.com/causalNLP/cladder)
- [CLadder README prompt fields and rung/type counts](https://github.com/causalNLP/cladder#prompting-the-model)
- [CLadder NeurIPS 2023 paper](https://proceedings.neurips.cc/paper_files/paper/2023/file/631bb9434d718ea309af82566347d607-Paper-Conference.pdf)
- [Author dataset mirror](https://huggingface.co/datasets/causalnlp/CLadder)
