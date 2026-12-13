# H2 causal operator

The local causal arm answers public CLadder prose where its parser and identified estimands apply. It receives only the model's background text, supplied information and question. A shared parser emits a typed graph, adjustment sets, query, and either tables of visible probabilities or deterministic mechanisms. The runtime gets those three UTF-8 fields via standard input. Opaque IDs are reattached by the launcher after the sandbox exits. Neither the model metadata nor grading labels enter the sandbox. Data and scorer provenance are maintained by independent custody.

## Arms and scope

| Arm | Computation |
| --- | --- |
| `causal` | Resolves adjustment via d-separation in the ancestral moral graph after deleting outgoing treatment edges. Identifies average effects with zero or one backdoor covariate or a single valid frontdoor mediator when the needed public probabilities are supplied. Estimates the effect on the treated with subgroup weights where identified. Supports single natural mediators without open backdoors and deterministic binary counterfactual rules. |
| `association` | Uses the same parsed record. Tests ordinary conditional differences, chooses the smaller adjustment set, treats a reported nonzero selected-subgroup correlation as evidence of an effect, and substitutes conditioning for an intervention on deterministic and synthetic models. |
| `prior` | Submits `no` for every case. The official source has equal binary-class counts. |
| `direct` | Uses unmodified Qwen2.5-Coder-0.5B-Instruct at `ea3f2471cf1b1f0db85067f1ef93848e38e88c25` and its official chat template. The full prose is visible in a fresh context. One CPU FP32 forward pass selects the larger of bare `No` and `Yes` token logits, with `No` winning an exact tie. |

The local parser handles an explicitly stated DAG of up to eight nodes, adjustment questions with named variables, marginal and joint-table association questions, ordered populated tables with up to two conditioning axes, and selected Boolean deterministic mechanisms. It uses exact template clauses and lexical matching to connect aliases to nodes. Ambiguous and unsupported mappings are failures. The official prose path uses the published generator's 0.005 sign threshold with displayed percentages. The rounded visible values can differ from the source's unrounded decision. General stochastic counterfactuals require a stated exogenous coupling. The IV graph plus instrument-conditioned probabilities alone does not identify a population average effect. The parser records a failure when it cannot establish the required estimand from the visible facts.

This local pair measures the effect of switching operators after one shared extraction from prose. The typed object is internal to both arms. A distinct structured-presentation crossing requires separate delivery and its own frozen model outputs. The direct checkpoint is a separate comparator, subject to development competency. The candidate supports candidate-parse replay by preserving the frozen typed record and deterministic prediction; an oracle comparison would need an independent grader-supplied reference.

## Finite SCM supplement

The synthetic input uses canonical topology structures from the pinned CLadder author's `phenomena.py`, with independent parameters, labels and baselines. `topologies.json` binds the shape alternatives. It is a separate task from official CLadder and from the registered upstream-generator reproduction.

Use the same graph background. Give every node's law using `Independent shared-uniform disturbances. Mechanisms: x | - = 50; y | x = 20 80`. Each row gives the probability that the node equals 1 as an integer percent. Use `-` for a root. Parents are comma-separated, and CPT rows are ordered lexicographically in their declared parent order, with the first parent the most significant bit. Every node uses an independent uniform `[0,1)` disturbance shared by its factual and action worlds. A node equals 1 when that disturbance is below its CPT entry. The engine integrates over rectangles defined by the thresholds of all live worlds. Unsupported premises fail. No source keys or model answers enter the input.

The admissible query forms are:

- `Association y given x=1 versus x=0 increases?`
- `Intervention y under x=1 versus x=0 increases?`
- `Counterfactual y under x=0 versus factual given x=1 decreases?`
- `Counterfactual y under x=0 versus population given x=1 increases?`

`factual` compares the intervened outcome in the abduced unit to the factual outcome of that unit. `population` compares the abduced unit to fresh population draws under the same action. Factual and intervention terms can contain multiple comma-separated assignments. The answer depends on strict increase/decrease with a `1e-12` numeric equality tolerance. Pair scoring and exact expected outcomes belong to independent custody.

## Execute

Use Rust `1.100.0`, edition 2024, and the Violet CPU worker. The launcher invokes the existing offline benchmark compiler and runtime namespaces. One invocation per request receives the full prompt under the 32 KiB visible UTF-8 cap and returns at most 8 KiB in 120 s. Each row contains both deterministic outcomes from an identical parse. The runner records input, binary, source and frozen prediction SHA-256 digests. Source runs in `/data/violet/x29-runs/h2`; labels and grading run separately.

```sh
flock /data/violet/x29-runs/queue.lock ./workflow/run-cpu --receipt "$worker" -- \
  python3 -B experiments/X-29/h2/run_offline.py "$projection" "$prediction_dir" --check
```

The hand-derived checks cover association reversal, same-unit abduction versus a fresh population, mediation, opening/closing a backdoor path, frontdoor eligibility, preserving a counterfactual answer under renaming, and cycle/impossible-evidence rejection.
