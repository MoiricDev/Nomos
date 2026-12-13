# A warehouse rule can compile and still mean something different

On the eight shared warehouse instructions, local Qwen2.5-1.5B-Instruct
and Codex with Luna Low each supplied seven formulas the Rust checker
could execute. Luna matched the publisher on all seven executable
formulas throughout the tested domain. Qwen matched on one. The
models saw the same instructions, proposition names and grammar.
The publisher formulas and trace labels stayed with the checker.
[Protocol](lifted-protocol.md) · [VLTL-Bench](https://arxiv.org/abs/2507.00877)

| Outcome | Qwen shared 8 | Luna Low shared 8 | Qwen all 25 |
| --- | ---: | ---: | ---: |
| Delivered any output | 8/8 | 8/8 | 25/25 |
| Formula compiled and used permitted names | 7/8 | 7/8 | 20/25 |
| Matched both published trace labels | 3/8 | 7/8 | 6/25 |
| Agreed with the reference on every tested history | 1/8 | 7/8 | 2/25 |
| Used the exact normalized publisher formula | 1/8 | 5/8 | 1/25 |

Four of Qwen's six passes on the released pair still disagreed with
the reference on another short history. One instruction said to
always avoid an action. Qwen's formula checked only the first step.
Both formulas passed the released pair. A two-step history with the
action absent first and present next exposes the missed obligation.
This example distinguishes both the written instruction and the
publisher formula from the model's draft.

## When the published formula is stronger than the wording

One instruction says that the first event can only happen after the
second. The publisher's strong-until formula requires the second
event eventually and permits the two events to happen together.
Conditional precedence can allow a history where neither event ever
happens. Strict precedence also rejects simultaneous first events.
[Reference temporal semantics](https://spot.lre.epita.fr/tl.pdf#page=7)

All four formulas, including Qwen's, passed the two released histories
for that row. Rust and a direct first-event calculation agreed on all
1,360 decisions across 340 histories for the publisher, Qwen and the
two precedence readings. The shortest publisher-versus-Qwen witness
has neither event ever happening. Both conditional readings agree
with Qwen there. On a two-step history where the restricted event
occurs in the second step with no prior or simultaneous prerequisite,
Qwen accepts while the publisher and both conditional readings reject.
The two witnesses answer different questions about the draft. The
registered publisher-agreement scores remain as measured.

The one Luna response the parser rejected came from that same row.
It used the unsupported past-time operator `once`. Reading `once` as
“at or before the current step,” the formula matched the inclusive
precedence reading on all 340 histories. This was a separate check on
the sealed response. Its vocabulary rejection and publisher-agreement
score remain part of the registered comparison.

## What this establishes for Violet

Keep grammar admission, consistency with example histories and
agreement with the source rule as distinct results. The checker can
produce a short history exposing the disagreement. Where a decision
depends on how the user meant the requirement, retain the competing
interpretations and seek evidence that distinguishes them before the
core commits. These abstract histories do not establish executable
warehouse reachability.

This is one public instruction per formula pattern, with eight matched
cases and known proposition names. The domain covers all histories
through four explicit states with the last one repeating. It leaves
longer and alternating histories, action-name binding and general
translation accuracy open. The hosted and local runtime contracts
differ. The model worker took 106.48 seconds on six physical CPU
cores. The eight hosted calls finished in 20.14 seconds under the
subscription harness. These are measured costs for different systems
and request counts. The native gate and trace worker took 2.43 seconds
and independent replay took 0.27 seconds. FabricO11y records 2278–2285
bind the fixtures, model calls, native outputs and wording control.
[Machine-readable evidence](lifted-result.json)

The binding follow-up replaces supplied proposition names with a
closed catalog over the original instructions, then measures the
span boundaries and referent sets separately.
[Warehouse catalog binding](binding-result.md)
