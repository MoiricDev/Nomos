# The published warehouse catalog recovered every marked action phrase

The Rust scanner found the exact action-phrase boundaries on all 976
original warehouse instructions after removing the publisher's span
markers. This includes all 701 distinct observations. Across 1,608
phrase occurrences, the correct action was in every candidate set.
Seventeen occurrences still admitted two object bindings. Independent
replay reproduced every span and candidate set.
[Protocol](binding-protocol.md) · [VLTL-Bench methods](https://arxiv.org/html/2507.00877#S3)

| Whole-instruction policy | Correct boundaries | Extra boundaries | Complete exact span sets |
| --- | ---: | ---: | ---: |
| Return every catalog match | 1,608/1,608 | 15 | 961/976 |
| Take the longest match at the earliest start | 1,608/1,608 | 0 | 976/976 |

For example, “collect the train cart” also contains the shorter match
“collect the train.” Keeping the longer phrase selects the author's
span. The fixed catalog, normalized case and punctuation, and source
inflection rule supplied every match on this release. The scan finds
what text names an action. Resolving a reference to a unique object,
linking repeated mentions to the same role, and translating the rule
remain distinct operations.

## What the object names leave open

| Binding evidence with author-marked spans | Complete uniquely correct rows | Distinct observations |
| --- | ---: | ---: |
| Canonical names | 42/976 | 8/701 |
| Add published action and item aliases | 959/976 | 684/701 |
| Also require distinct atoms across roles | 959/976 | 684/701 |
| Filter the joint candidates with both released trace labels | 974/976 | 699/701 |

Canonical names matched 173 of 1,588 distinct proposition roles. The
alias catalog recovered the correct atom for all 1,588 and resolved
1,571 uniquely. Requiring distinct atoms across roles changed zero
outcomes. The 17 ambiguous assignments came from shared aliases.
For example, “tree fruit” can refer to an apple or an orange. In a
released delivery example, the two author-labeled histories preserved
only the apple assignment. Across the 17 ambiguous rows, the trace
test resolved 15 and retained both candidates on two. The remaining
phrases were “the bag” (backpack or suitcase) and “the cooking
device” (microwave or oven). It retained the reference on all 976
rows and admitted zero wrong assignments.
[Item alias catalog](https://github.com/Dubascudes/VLTL-Bench/blob/383baea8210b93fe9fa7d14edd4757e5b3464e82/dataset_generators/object_names.txt)

Use the catalog to propose exact action and object candidates when
the instruction vocabulary has a verified source. Preserve set-valued
bindings when the text remains ambiguous. The trace result uses the
published formula and histories constructed from the reference
actions. It measures the additional information in those test records.
An operational commit would require its own applicable evidence.

This source-specific result uses the same catalog that generated the
benchmark language. It establishes coverage within that controlled
setting. New language, unseen aliases, role assignment, and temporal
translation require their own tests. The first native worker took
2.80 seconds including projection, compilation, tests and replay on
one core. Independent scoring checked all 1,986 trace results and
matched the sealed native candidate sets. The raw scanner replay
preserved the earlier three mode outputs byte for byte. FabricO11y
records 2287–2290 identify both experiments and independent grades.
[Machine-readable results](binding-result.json)

The paired whole-instruction follow-up checked whether exposing these
same matches helped the model turn instructions into executable rules.
It isolated a spelling problem at the native admission boundary and
found semantic errors beyond the two publisher examples.
[Whole-instruction translation](composition-result.md)
