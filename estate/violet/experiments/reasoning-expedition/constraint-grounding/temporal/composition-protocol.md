# Compare a composed warehouse translator with the same standalone model

The published catalog recovered every action phrase on the warehouse
release. The matched translation study supplied proposition names to
both models. This study joins those steps and checks whether the
native span and binding context helps interpret an original instruction.
[Catalog binding](binding-result.md) · [Language-to-formula comparison](lifted-result.md)

Select eight distinct original instructions. Exclude the original
token sequences corresponding to the 25 previously sampled formula
representatives. Sort by SHA-256 of `violet-vltl-composite-v1`, a zero
byte and the decimal publisher ID. Take two unambiguous instructions
with one detected role, two with two roles, one with three roles,
one with repeated mentions of an unambiguous role, and two with an
ambiguous catalog match. Count ambiguity first, then repetition.
Deduplicate by exact original tokens. Group equal candidate sets into
roles numbered by first mention, and keep all candidates in each set.
Retain trailing clause punctuation in the role-marked view.

Give Codex Luna Low the original sentence, full released action and
item catalog, typed action signatures and formula grammar in both
conditions. The composed condition adds the deterministic role-marked
view and possible bindings from the previously sealed whole-sentence
scan. Both use an identical one-line formula-and-bindings response
contract with `hold` for unresolved binding. Use one ephemeral call
per condition per instruction, in adjacent standalone and composed
pairs. Freeze the exact prompts and scorer before dispatch. The
catalog adds the same source information to both conditions. The
composed view selects and organizes information the standalone can
derive from that catalog. Realized prompt length may differ.

Pass both outputs to the same Rust admission gate. Check grammar,
scope and catalog membership, and require bound roles to match the
formula's used roles. Role numbers may be renamed freely. Compare
the complete set of canonical atoms to the source. Keep hold,
transport failure, malformed draft, grammar failure, and an admitted
draft with a behavioral disagreement as separate results.

Evaluate the original trace pair on each admitted draft. Compare
the reference and proposed rules on the same canonical-action history,
projected separately through each binding. Enumerate all histories
through four explicit states with zero or one action per state over
the union of both atom sets. The last state repeats. This avoids
mistaking equal abstract proposition bits for equal grounded rules.
Preserve the earliest distinguishing history when there is one. The
publisher traces retain all their original actions per state.

Compare complete binding and bounded behavioral agreement, and report
the direction of each paired change. Qualify a useful development
result only if the composed route increases complete and behaviorally
matching drafts without losing a correct draft or increasing resolved
answers on catalog-ambiguous cases. Also report how many drafts the
same native ambiguity policy would hold in either arm. Neither this
public panel nor exact bounded replay establishes warehouse
reachability, new vocabulary generalization or full logical equivalence.
