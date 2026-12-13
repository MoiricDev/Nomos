# Bind warehouse phrases to actions and arguments

The [warehouse translation study](lifted-result.md) gave the models
the names of the propositions in each rule. This study holds the
publisher's token spans fixed and asks which canonical action and
arguments each span names. The author treats span identification,
grounding and logical translation as distinct measurements.
[VLTL-Bench methods](https://arxiv.org/html/2507.00877#S3)

Use all 976 rows of the pinned warehouse benchmark. Project the
marked tokens of the original instruction using the published span
indices. Keep separate occurrences of the same proposition and
require each occurrence to support the same action. The
candidate sees the spans and allowed vocabulary. Canonical answer
dictionaries, trace labels and published formulas stay outside the
binding executable. Score 1,588 propositions and complete rows,
with a separate report deduplicated by original instruction and
marked spans.

Take the public scenario's five action schemas, two location names,
80 item names, and released action and item synonyms from the same
publisher revision. The resolver renders those types as zero-argument
verbs, verbs naming an item, or verbs naming an item and destination.
It normalizes ASCII case, punctuation and separators and includes
the generator's first-word gerund transform. Compare canonical names
alone with the same machinery given the published synonyms. For a
third arm, keep an interpretation only when it occurs in a complete
assignment with distinct canonical atoms across proposition roles.
Distinctness comes from the publisher's generator. Give all matches
the same status and leave collisions unresolved.
[Scenario schema](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/dataset_generators/scenarios.yaml)
· [Action aliases](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/dataset_generators/synonyms/warehouse_actions.txt)
· [Item aliases](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/dataset_generators/object_names.txt)
· [Generator](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/dataset_generators/LTL_dataset_generator.py)

After sealing the binding outputs, apply a separate evidence test.
Hold the published temporal formula fixed and reproject the two
released action histories for every complete joint assignment.
Retain assignments consistent with both labels. Count how many
previously ambiguous rows resolve, how often the reference is retained,
and which ambiguities survive. Because these traces were constructed
from the reference actions, trace-label access is a measured advantage
under this benchmark. Keep it separate from text-only binding.

The Rust worker emits all candidates. The independent grader rebuilds
the complete sets and recomputes trace evaluation from pinned inputs.
Report singleton precision, missing roles, collisions, full-row exact
matches and ambiguity before and after each intervention. This is a
closed vocabulary supplied by the benchmark author. The first arm
tests known aliases with supplied spans. The follow-up removes those
span annotations from the candidate inputs.

## Whole-instruction follow-up

Remove the span indices from the candidate inputs while keeping the
original 976 sentences and the pinned action and item catalog.
Evaluate two search policies over the original token sequences. The
first returns every contiguous interval with an exact catalog match.
The second selects the earliest available match, then the longest
matching interval at that start, and resumes after that interval.
Both return all atom candidates for each selected interval. They
neither see nor predict the author's proposition role numbers.

Score exact half-open token intervals against the publisher marks,
count repeated mentions separately, and measure reference binding
coverage on the matched intervals. Include extra proposals, missed
intervals, complete-sentence span matches, ambiguous bindings and
deduplicated instruction groups. Use an independent implementation
for the complete interval sets and the greedy policy. Separate this
follow-up from the marked-span results. Both use a catalog supplied
by the same dataset generator, so the comparison measures recovery
on this released vocabulary and sentence construction.
