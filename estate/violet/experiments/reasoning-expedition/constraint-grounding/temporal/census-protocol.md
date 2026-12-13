# Warehouse rule mutation census

Measure whether a rule can pass both released warehouse histories
while predicting different behavior from the reference formula. This
follows the isolated operator result and extends it to every row of
the same pinned release. The translation task and its trace score
retain their original meaning. The census asks how much additional
evidence a decision to commit a rule requires.
[Warehouse replay](result.md) · [VLTL-Bench](https://arxiv.org/abs/2507.00877)

Freeze four families before grading. Replace one occurrence of a unary
operator with each other unary operator, do the same for binary
operators, swap each pair of proposition roles throughout the formula,
and substitute each other published formula template with the same
proposition inventory. Deduplicate exact replacements within each
row and family. A candidate shared by two families remains one case
in each family. The operator families follow the Rust evaluator's
supported token vocabulary. Each change keeps the original canonical
action grounding.

Measure three levels of evidence:

1. Score the changed rule on the two original histories with labels
   hidden from the native evaluator.
2. Compare the original and changed rules on all nonempty histories
   of up to four states over the named propositions. All states and
   transitions in that alphabet are eligible. Evaluate each history
   with the final state repeating, as in the released-trace replay.
3. Repeat the comparison on a small graph made from the two released
   histories. Allowed starts and ends are the histories' recorded
   starts and ends. Every explicit adjacent transition must appear
   in one of those histories. The last state then repeats under the
   same evaluation rule. This permits recombining transitions at
   shared states. Its results measure support under a declared toy
   graph built from the examples. Warehouse reachability requires an
   independently specified or executable world model.

Choose the minimum distinguishing witness by shortest history and
then ascending numerical order over its proposition masks. A found
witness certifies a behavioral difference under the chosen trace
semantics. Exhausting four states without one establishes agreement
only within the tested domain. Report mutations with a witness,
mutations that escape the released pair despite a witness, the share
of source rows affected, and how many escaping mutations remain
distinguishable within the observed graph. Keep all family counts and
the row-level aggregate. These are developmental scope estimates on
constructed edits to published rules, with clustered cases and no
measurement of natural translator error rates.

Rust 1.100.0, edition 2024, runs one bounded CPU worker. The native
pair checker and witness walker receive only projected TSV records in
an offline sandbox. Freeze outputs and input hashes before independent
scoring from the publisher JSONL. Build the manifest and TSV files
with `census.py` from `warehouse.jsonl` and its pinned `inputs.tsv`
projection. Keep hashes, a replayable summary, and an example in the
knowledge base.
