# Published warehouse traces can hide a change in rule meaning

The Rust evaluator matched all **1,952 released judgments** in the
VLTL-Bench warehouse file. Every one of the 976 instruction records
had a correctly accepted positive history and a correctly rejected
negative history under the generator's equivalence semantics. The
same predictions survived the isolated change to one-way implication.
Even the six histories from the three records containing the
changed operator produced identical bits in both modes.
[Benchmark paper](https://arxiv.org/abs/2507.00877)
· [Pinned warehouse release](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/VLTL-Bench/benchmark/warehouse.jsonl)

The generators and the evaluation script use different meanings
for the operator. A separate exhaustive comparison over all eight
one-state valuations exposed the difference at two points. A one-state
trace repeats, so these are also exact counterexamples between the
two formal formulas. In the table, a 1 in an input column means
the corresponding proposition is true. The two output columns
indicate whether the rule accepts the history.
[Generator mapping](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/dataset_generators/LTL_dataset_generator.py#L72)
· [Evaluator mapping](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/evaluation/end_to_end.py#L59)

| Three proposition values | Equivalence | One-way implication |
| --- | ---: | ---: |
| 0, 1, 0 | Accept | Reject |
| 0, 0, 1 | Reject | Accept |

Use the published pairs to check formula execution and canonical
grounding under the frozen conventions. To test interpretations
that disagree about an operator, choose a trace where their
predictions differ. Validate that trace against the world model
when the question is about reachable warehouse behavior. This audit
establishes logical distinguishability. It leaves physical
reachability and end-to-end natural-language interpretation open.

The independent scorer joined all source rows back to their
exact projected inputs and checked both sets of predictions.
Input and output replay were byte-identical. Three Rust tests
passed, including precedence, terminal self-loops and the operator
change. The first one-core worker took 0.71 seconds for projection
replay, testing, compilation and both evaluations. The independent
label scoring took 0.12 seconds. The exhaustive witness worker
rebuilt the same executable by hash and took 0.56 seconds.
[Protocol](protocol.md) · [Machine-readable evidence](result.json)

The follow-up covers every released warehouse row and measures how
many additional differences can be exposed by recombining observed
transitions. [Warehouse rule mutation census](census-result.md)
