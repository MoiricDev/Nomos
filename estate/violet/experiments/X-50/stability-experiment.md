# X-50 finite-horizon stability experiment

## Question

Can the frozen V5 brain preserve the checked decision under a paraphrase and change it when the user changes a constraint? A local rise in the distance between two workspaces could come from RMS normalization, from feeding the previous thought back into the next step, or from sustained separation across the rollout. The registered 4.0× qualification failed at depth 2. Keep that result alongside the diagnostic.

## Numerical measurement

Freeze the semantic candidates and their independent expectations before reading the numerical traces. Use the six first observations selected by the existing held Train-probe family sampler, preserving batch order. Run CPU Flex on the pinned V5 checkpoint and Train manifest with fixed initial memory context. Cross seeds 50, 51, and 52 with sign perturbation amplitudes 0.001, 0.0001, and 0.01. Measure the baseline condition first. Trace 32 steps per condition.

For each family, report the Frobenius distance before and after each step's RMS normalization, its ratio after normalization to the realized starting distance, the peak and final gains, and workspace and thought maxima. Report the centered participation ratio of the six unperturbed pooled thoughts at each depth. Record a zero starting distance as a precision loss and leave its gain undefined. At depth 2, also run the perturbed workspace with the unperturbed previous thought and compare its output to the same baseline. A smaller distance in that replay indicates a contribution from thought feedback for that input. Verify the observed unperturbed state against the ordinary recurrent step at each depth.

Use the BARB binary `x50-stability-trace` with `--manifest`, `--manifest-sha256`, `--policy`, `--policy-sha256`, `--seed`, and `--scale`. Its JSON schema is `barb.x50.recurrence-diagnostic.v1`. Qualification continues to use the separate `--x50-qualify-brain` operation.

## Decision measurement

Use 48 Train-only triples, eight per family across recall, correction, prose constraints, clarification, formal operators, and Rust lock order. Bind every proposed decision to a case ID and variant. Keep expectations and executable witnesses separate from the candidate input. For each variant start a fresh session, replay its complete turn sequence, and record the final typed decision at fixed depths 1, 2, 8, and 32. Retain the actual step count, route, candidate coverage where observable, verifier outcome, and rendering fidelity. A missing decision fails. Report missing observations separately from observed incorrect decisions.

Score each original and paraphrase against the same expected decision. Both must pass for a successful invariance pair. Score the original and changed variant against their distinct expectations. Both must pass for a successful sensitivity pair. Publish counts with their denominators by family and depth, with failure attribution limited to what the trace establishes. These Train diagnostics support mechanism investigation. The registered Dev and SansIO comparisons govern translator funding.

## Interpretation and funding

An arithmetic discrepancy requires a corrected implementation and a repeat of the frozen qualification. A correct implementation that exceeds its bound retains the failed qualification. A transient peak together with correct task decisions supports preregistering a prospective decision-based criterion on fresh cases. Persistent gain and incorrect decisions motivate work on recurrence or state use, guided by the failure attribution. A mixed result records support separately by family and depth.

Apply the [Colab launch protocol](launch-protocol.md) to qualified inputs. The diagnostic supplies neither a training qualification nor a funding score.
