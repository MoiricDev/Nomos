# Executable evidence resolved Taxi rules that the model treated as equivalent

When given a reachable counterexample, the native checker distinguished
the reference rule from every one of 20 altered rules. Qwen2.5-1.5B-Instruct
chose “both rules” on all 48 prompts, including checks where the two
rules gave different predictions for a recorded event. That answer was
correct for the four equivalence controls in each condition.
[Matched protocol](taxi-review-protocol.md) · [Executable Taxi replay](taxi-result.md)

| Decision | Two routine examples | One example replaced by a counterexample |
| --- | ---: | ---: |
| Model selected the only matching rule | 0/20 | 0/20 |
| Model selected both on equivalent controls | 4/4 | 4/4 |
| Checker found a unique match from the two records | 0/24 | 20/24 |
| Checker accepted with the prior equivalence certificate available | 4/24 | 24/24 |
| Checker accepted when model agreement was also required | 4/24 | 4/24 |

The extra simulator record gave the two-rule checker a decisive
observation in every altered case. The checker with the same records
and the same equivalence certificate admitted all 24 correct witness
decisions. Adding the model as a veto held 20 of them and prevented
zero wrong admissions. The model showed zero paired wins and losses
on the altered rules, so the preregistered model-improvement gate
failed. Its four control prompts matched across conditions in both
returned text and logits.

Use the executor to decide compatibility when the rule alternatives
and the relevant simulator fields are already typed. A language model
can still propose a rule or map an instruction to a predicate. These
measurements concern one checkpoint, one single-token response format,
six prewritten predicates and a deterministic simulator. The menu
contained the reference rule. The experiment leaves open whether a
better learned compiler or another response format can use the
simulator evidence effectively.

The example prompts used 8,921 input tokens and the witness prompts
used 9,041. Both used 24 output tokens. The full model worker used one
FP32 checkpoint load, batches of four, six physical CPU cores, 168.93
seconds and about 6.77 GB peak cgroup memory. Native fixture preparation
including Rust compilation and replay took 1.72 seconds on one core.
Independent scoring took 0.17 seconds. Those worker times cover different
stages. FabricO11y has records 2273–2276 for the roster, fixture
preparation, model and independent grade. [Machine-readable evidence](taxi-review-result.json)
