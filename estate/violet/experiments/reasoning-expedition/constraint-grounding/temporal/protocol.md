# Check warehouse rules against their published traces

The warehouse release of VLTL-Bench pairs an instruction with a
formula describing events over time and two example histories. One
history is labeled as satisfying the formula and one as violating it.
Test the histories with a native evaluator before using them to
compare learned interpretations. This is a separate domain from
Unicode segmentation and exercises temporal meaning.
[Benchmark paper](https://arxiv.org/abs/2507.00877)
· [Pinned warehouse release](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/VLTL-Bench/benchmark/warehouse.jsonl)

## Frozen input and meaning

Use all 976 rows of the warehouse benchmark file at author repository
commit `383baea8210b93fe9fa7d14edd4757e5b3464e82`. Its SHA-256 is
`5d03afef8441ac35464300d140d3985e852e7e098c5fa36888daa031abca786e`.
Project each history onto its named propositions using the row's
canonical action and arguments. Assign opaque identifiers and strip
the positive and negative labels from the evaluator inputs. Retain
all 1,952 predictions. The independent scorer rebuilds that projection
from the pinned source and checks both labels per row.

Evaluate at the first state and interpret the final state as
repeating. For example, a request to hold a condition at the next
step of a one-state history reads that same state. This follows the
tail behavior of the author's evaluator. Restrict the operator
vocabulary to the operators in the frozen file.
[Author checker](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/evaluation/end_to_end.py#L44)
· [Spot temporal semantics](https://spot.lre.epita.fr/tl.pdf)

## Change one operator

The author generator translates `double_implies` to logical
equivalence. Its evaluation script maps that token to one-way
implication. These operations differ when the left proposition
is false and the right is true. Run the same Rust checker twice
and change only that operator. Record the paired prediction
differences on the rows containing it and the other rows. The
one-way arm is an isolated operator control. It uses the same
parser and trace semantics as the equivalence arm.
[Author generator](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/dataset_generators/LTL_dataset_generator.py#L72)

The principal check is positive and negative label agreement
under the generator's equivalence semantics. Report
counterexamples with proposition states and disclose any absent
or unresolved comparisons. The data retain the published
denominator. A follow-up should qualify its exact formula and
trace conventions before using results to grade a proposed
interpretation. This check concerns the released formula and
histories. Natural-language interpretation and action-policy
evaluation require their own measurements.

## Follow-up when the published histories agree

If the two modes agree on every released trace, inspect the shared
three-proposition equivalence template at all eight one-state valuations.
A one-state trace repeats indefinitely, so the formula reduces to a
Boolean predicate. Compare the native results to a separate Boolean
calculation. Keep these mathematical counterexamples distinct from
the published histories. Warehouse dynamics can restrict which
valuations are physically reachable.
