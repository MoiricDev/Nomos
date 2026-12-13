# Compare formula selection with compilation from room judgments

The preceding CleanUp World experiment reached a coverage ceiling
by choosing between two frozen proposals. This experiment widens
the available candidates to every four-room formula found in the
development split. An exact native compiler turns concrete room
judgments into a rule. The strongest matched model control can pick
from the same formula deck.
[Previous coverage limit](cleanup-arbitration-result.md)

## Prepare the shared domain

Reserve 24 new held navigation instructions, six per source family,
with SHA-256 domain `violet-cleanup-compiled-proposals-v1`. Exclude
the conflicting normalized instruction and both earlier 24-case
panels from training and selection. Use the remaining 376 navigation
instructions as development data. Deduplicate the development
formula texts after whitespace normalization, sort them, and
assign stable IDs. The native five-neighbor baseline uses only
the development split.

## Compile a minimum set of separating histories

Enumerate every sequence of one through four listed states with
one occupied room or outside per step and each possible loop
entry. Order by length, loop entry, then lexical room index. Evaluate
every deck formula on each history. Each history separates those
formula pairs with opposite truth values. Find a minimum collection
covering every formula pair by exhaustive fixed-depth branching
from the information lower bound. Deduplicate histories that cover
the same pairs. Keep the earliest equivalent partition as its
representative.

Freeze the selected histories and the binary truth signature of
every candidate. Every selected set must distinguish every pair.
If the set has `k` histories and the deck has `n` formulas,
`2^k >= n` is a lower bound. The exhaustive search handles cases
where that bound is insufficient. An independent evaluator checks
the selected histories and the minimality claim within this finite
universe. A minimum separating set can allow an incorrect bit to
land exactly on another valid signature.

## Compare one-call conditions

Both hosted arms see the same original instruction, room vocabulary
and bracketed room markings. The formula condition sees every
candidate with its ID and returns one ID or a hold. The history
condition sees the minimum separating set and two additional
order-sensitive probes, with no formulas or target bits. The
additional histories share length, loop entry, start and end
rooms and room counts, and differ under at least one deck formula.
Choose the pair by a case hash from all eligible pairs. Hash-shuffle
the displayed positions for each case. These probe positions are
reserved for independent scoring and a secondary consistency guard.

Use one isolated Codex Luna Low call per arm per test item,
alternating the first arm within adjacent pairs. Match request and
response limits at 4,096 bytes and use a 90-second cutoff. Decode
the history arm only from its base positions. Admit an exact
matching signature, and hold on a missing, malformed or unmatched
response. As a secondary policy, additionally require both probe
judgments to agree with the decoded formula.

## Endpoints

Use independent, complete temporal equivalence to the published
formula over four Boolean room predicates. Report score, wrong
admissions, holds and paired gains against both standalone
controls. Retain correct rules absent from the native top result,
invalid and unmatched response counts, probe agreement with the
source, and probe consistency failures even when decoding was
correct. Score held probe pairs for both controls' selected formulas.
Advance the history route only with at least four net paired wins
and one-sided exact conditional `p <= 0.10` over each control, with
no increase in wrong admissions. The experiment measures selection
from a closed formula deck. General rule construction, stronger
mechanistic claims and physical execution have separate endpoints.
