# Native action spans helped, and the rule format hid correct drafts

On eight public warehouse instructions, the same Codex Luna Low model
produced zero exact rules with the catalog alone and two when Violet
also supplied the action phrases and their candidate bindings. One of
the two chose an unresolved object, so only one cleared the shared
ambiguity rule. The composed route missed its predeclared requirement
to avoid an increase in unqualified resolutions. [Protocol](composition-protocol.md)

Both arms received the original instruction, the same entire alias
catalog and one call per case. Violet added an ordered, role-marked
view and set-valued matches in the composed arm. All 16 calls delivered
on Codex CLI 0.167.1 through ChatGPT sign-in. The provider reported
109,429 input and 216 output tokens for standalone, and 109,795 input
and 270 output tokens for composed. These counts include the respective
provider context. The direct prompts totaled 63,544 and 64,846 bytes.
The bounded host worker took 57.99 seconds for dispatch and collection.
Native compilation, six tests and byte-matched replay took 1.92 seconds
on one core. This was a sequential hosted comparison with different
cache usage across arms.

| Outcome across eight instructions per arm | Standalone | Composed |
| --- | ---: | ---: |
| Passed the original strict Rust gate | 0 | 2 |
| Bounded matches under the original contract | 0 | 2 |
| Bounded matches with unambiguous bindings | 0 | 1 |
| Passed after exact name substitution | 6 | 7 |
| Matched both publisher examples after substitution | 6 | 7 |
| Matched every bounded history after substitution | 4 | 6 |
| Matched every bounded history with unambiguous bindings after substitution | 3 | 5 |

## What the diagnostic changed

The original format asked for a rule and an explicit role-to-action
binding table. The prompt omitted an explicit sentence restricting
the formula to role symbols. Every one of the 11 formula rejects used
canonical action names inside the formula and repeated the same names
in valid bindings. A post-grade diagnostic replaced those exact action
names with their declared roles, leaving every operator, operand order,
binding and hold intact. All 11 then passed the same Rust gate. This used
the already delivered proposals and required zero additional model
calls. Independent evaluators reproduced both sets of results.

After that change, three admitted rules still differed from the
reference. All three had passed both publisher-labeled examples:

- The standalone rule for row 5735 required the idle-then-help trigger
  only at the start. In a history with no tracked action initially,
  then idle, then get help and no delivery, it accepted and the
  publisher rule rejected. The composed rule preserved the global
  scope and matched all 340 checked histories.
- In the composed repeated-mention case, row 2636, the rule added a
  search requirement when no help was called. An entirely inactive
  history separated it from the publisher rule. The standalone model
  held on this unambiguous case.
- On row 6922 the standalone rule chose a suitcase for “bag.” A
  one-state history delivering a backpack to the loading dock
  separated that choice from the publisher rule. The composed model
  held on the ambiguous term.

## Simultaneous actions

The initial zero-or-one-action alphabet could miss a defect in a rule
that governs two actions occurring together. Row 7851 is such a rule.
An additional replay allowed each subset of the tracked actions at
each state. Across all 13 admitted drafts, it compared 20,540 histories
through four states. The same three drafts differed, and the qualified
counts stayed at three standalone and five composed. The composed
draft on row 7851 matched all 340 histories in its expanded scope,
including the state with both actions. Under the expanded alphabet,
row 5735 has an even shorter disagreement. Start with neither action,
then let idle and get help occur together and repeat, with no delivery.
The standalone draft accepts and the reference rejects.

Violet can retain exact whole-phrase extraction and lower canonical
action names through the model's explicit bindings. Promotion of a
temporal rule still requires separate evidence for reference resolution
and behavior. Preserve the binding candidate set and ask about the
specific object choice when it changes the outcome. Use executable
distinguishing histories to check the temporal rule. The repaired
comparison reused eight public development cases. All compared
histories have up to four explicit states with a repeating final
state. Broader language and real warehouse reachability remain open.
[Catalog binding](binding-result.md) · [Machine-readable evidence](composition-result.json)

FabricO11y records 2292–2298 bind the paired preparation, hosted calls,
both native passes and both independent checks. The diagnostic native
and independent workers took 1.67 and 0.12 seconds respectively on one
core each. Records 2300–2301 bind the concurrent replay. Its independent
reader was revised to verify the existing publisher-trace field after
the first attempt encountered a schema mismatch.

A fresh preregistered comparison put the same exact spelling adapter
in both arms before grading and checked the resulting rules for
full temporal equivalence. [Fresh comparison](composition-fresh-result.md)
