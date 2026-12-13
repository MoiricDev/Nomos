# Fresh paired warehouse grounding comparison

The first paired warehouse translation experiment exposed response
spelling failures, object ambiguity and real temporal disagreements.
This comparison moves exact action spelling into a common native
adapter before scoring and evaluates a fresh set of instructions.
[First comparison](composition-result.md)

## Enroll cases

Use the pinned publisher warehouse release and the previously sealed
native phrase scan. Exclude exact original token sequences for all
25 previously sampled formula representatives and eight first
comparison cases. Deduplicate by exact original tokens. Order by the
SHA-256 of `violet-vltl-composite-v2`, a zero byte and publisher ID.
Take six unambiguous single-role cases, six unambiguous two-role
cases, four unambiguous three-role cases, four unambiguous cases with
repeated mentions and four catalog-ambiguous cases. Assign ambiguity
before repetition and repetition before role count. Use only the
scan results to assign the strata. The same publications, grammar
and catalog can occur in both panels.

## Compare the same model and interface

Give both conditions the exact original instruction, complete released
action and object catalog, formula grammar, and one explicit example
of role names and canonical bindings. Both can return `hold`.
The composed condition also receives the deterministic marked view
and compatible candidate sets from the sealed scan. No formulas or
source judgment traces appear in the prompts.

Use one isolated Codex Luna Low call per arm and case, 48 total.
Dispatch each pair adjacently in enrollment order, alternating which
arm comes first. Cap each request at 12,288 bytes, response at 4,096
bytes and each call at 90 seconds. Record output, input, cached
tokens and call time separately. Keep unavailable responses in the
denominator and report the reason. Independently freeze the roster
and scorer with the request manifest before dispatch.

Run the strict Rust parser to measure spelling compliance. Then run
its canonical-action mode. A declared action that appears as a
whole term in the formula can become its own role symbol. The
mapping must contain distinct valid roles and exact distinct
catalog actions. The parser uses the same grammar and checks that
every declared role is used after lowering. An unsupported action,
binding collision, or malformed expression cannot be corrected by
the spelling adapter.

## Decide what the result supports

Score candidate bindings and behavior separately. Require a complete
reference atom set and agreement over every history of one to four
states, with every subset of tracked canonical actions allowed per
state and the last state repeated indefinitely. The tracked atoms are
the union of proposal and reference. Also retain the two publisher
trace judgments and earliest distinguishing history. Raw model
holds and unresolved object guesses are separate outcomes. Apply
the same hard catalog ambiguity policy to both arms, so every
catalog-ambiguous case is held pending additional source evidence.

The primary comparison is the paired complete binding and bounded
behavior match on the 20 unambiguous cases. Advance the marked
view to further verification only if it gains at least four net
matches, passes a one-sided exact conditional sign test at
`p <= 0.10`, and preserves the common ambiguity hold. Count
discordant pairs in both directions. The numerical gate is an
engineering criterion on this stratified panel. Report outcomes
by stratum and all language-to-rule failure categories. The
registered endpoint is bounded and closed-catalog. Full temporal
equivalence, unseen vocabulary, human intent and system
authorization have separate evidence requirements.
