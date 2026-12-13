# Translate published warehouse instructions into executable temporal rules

The [Taxi study](taxi-review-result.md) began with executable rules and
gave validation to the native checker. This screen tests the step
before that. A proposer receives an instruction with already named
propositions and must produce a temporal formula. No answer options,
publisher formulas, or example histories appear in the prompt.
[VLTL-Bench paper](https://arxiv.org/abs/2507.00877)
· [Pinned warehouse data](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/VLTL-Bench/benchmark/warehouse.jsonl)

Use the pinned 976-row release from the warehouse census. Group by
the exact sequence of reference-formula tokens. Within each of the 25
groups take the minimum SHA-256 of `violet-vltl-lifted-v1`, a zero
byte and the decimal source ID. Sort the selected rows by that hash
and use its first 24 hex characters as the public case ID. Pass the
publisher's lifted sentence, allowed proposition names, operator
definitions and one-line output contract. Send all 25 frozen prompts
to the local Qwen2.5-1.5B-Instruct checkpoint. Send the first eight
unchanged prompts, one ephemeral call per item, to Codex with Luna
Low through the subscription-only provider harness. Keep any hosted
transport failure or unattempted request in the registered denominator.
Compare the two models on those specified eight cases and describe
Qwen's wider panel separately. Transport, generation limits and model
runtime differ, so this comparison measures the configured systems.

Reject empty proposals, unknown tokens, out-of-scope propositions and
invalid grammar separately. Allow ASCII whitespace and attached
parentheses to normalize. Never rewrite the operator, strip prose or
pick a rule from a menu. The gate sees only the proposed formula and
allowed proposition set. Inputs exceeding the frozen 8,192-byte or
ASCII contract become a vocabulary failure. This defines the public
interface and preserves invalid deliveries for measurement.

For each admitted formula, evaluate the two publisher histories and
also compare with the publisher formula on every nonempty history up
to four states over its named propositions. The final state repeats.
Keep the shortest counterexample in numerical order for ties. Report
format admission, exact normalized formula match, bounded semantic
agreement and both published labels agreeing in the presence of a
distinguishing history. The prior warehouse census established why
those labels and the bounded check answer different questions.
[Reference semantics and verified publisher labels](result.md)
· [Mutation census](census-result.md)

Freeze model outputs before the Rust gate and trace evaluation. The
independent grader reconstructs the selected rows from the publisher
file, checks prompt identity, parses the formulas independently,
and recomputes both released labels and all bounded counterexamples.
Treat a malformed response as a compiler-interface outcome and a
distinguishing history as semantic evidence. Passing through length
four leaves untested histories open. This public development panel
does not test original action-name grounding or generalization to
unseen formula families.

## Source wording follow-up

The first grading pass exposed a source ambiguity in the rule that
one proposition can only happen after another. Test the published
strong-until formula, the sealed model formula, and two precedence
interpretations over all two-proposition traces through four states.
Both precedence interpretations permit the prerequisite to never occur
when the restricted event never occurs. One permits simultaneous
occurrence and the other requires an earlier prerequisite. Compare
native results with direct first-event times and report which readings
the released trace pair can distinguish. Preserve the original scores.
[Strong and weak until semantics](https://spot.lre.epita.fr/tl.pdf#page=7)
