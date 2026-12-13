# Check a requirement before Violet acts on it

Can an independent boundary probe catch a misunderstood rule before
Violet commits to a solution? Use the Unicode 18.0 extended grapheme
rules. A grapheme boundary is a place where an application can split
text into user-perceived characters. The check is observable at one
offset. For instance, a model can implement the surrounding rules
correctly and still split one joined Indic sequence in the wrong place.
[Normative rules, UAX #29 revision 49](https://www.unicode.org/reports/tr29/tr29-49.html#Grapheme_Cluster_Boundary_Rules)

## Authority and domain

Use the Unicode Consortium's released `GraphemeBreakTest.txt` for native
labels. Its SHA-256 is
`b0cf047ee94485bbdc846de2b902f5f8a815f6b674f9d04223cddadd91c9df31`.
It is available from the publisher and the Fedora
`unicode-ucd-18.0.0-2.fc44` package. The literal break marks are the
labels. Rule tags in the comments record the winning rule for grouping
and keep rare cases visible. Use extended grapheme clustering at
Unicode 18.0 throughout the main comparison.
[Official test file](https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakTest.txt)
· [Unicode data license](https://www.unicode.org/license.txt)

Give the three model arms the same named profile, version, source
rules, property codebook, and finite set of scalar sequences and offsets.
Remove the literal markers, rule tags, comments and original row numbers
from that input. Shuffle the unlabeled sequences by a pinned hash.
Use the property tables from the same UCD release. Segmentation library
results may serve as a cross-check only after their Unicode data version
is established. The workstation's ICU 77.1 is version-mismatched.

| Unicode 18 property input | SHA-256 |
| --- | --- |
| `auxiliary/GraphemeBreakProperty.txt` | `0839dcb79e4ac639ecd538b1abf7c9d22e3f9dd265b7e182d33627aa4d75b45a` |
| `DerivedCoreProperties.txt` | `09c928886a178fcafd93c29e4bd59073a058e5a100b716d425cb563ab50f68c9` |
| `emoji/emoji-data.txt` | `80d00f8e616a0ef27fd6b8de3b758c06383b5d917e2977709578e68baf733bf1` |

The mechanistic comparison spans the 14 published internal rule
groups (3, 4, 5, 6, 7, 8, 9, 9.1, 9.2, 9.3, 11, 12, 13, and 999).
The release yields 851 distinct scalar sequences and 1,351 distinct
interior offsets. Groups 3 and 12 have two eligible source rows each.
Reserve two row-disjoint anchors per group as a coverage requirement.
Keep input sequences disjoint across frozen development and evaluation
pools even if one sequence contributes multiple offsets. Keep a
named development partition and assess the generalization on the
remaining official offsets. The independent evaluator seals exact
denominators and group mappings before candidate invocation.
Report the group result and the underlying counts. Multiple offsets in
one sequence do not create independent observations.

## Candidate boundary

One Rust evaluator interprets a versioned, ordered restricted rule
language. A rule has a left sequence pattern, a right sequence pattern,
and a break result. The first match wins. Patterns use property
predicates, negation, concatenation, union, repetition, and explicit
start/end anchors. The Unicode properties are inputs to the evaluator.
The evaluator matches a left pattern against the prefix ending immediately
before the offset, and a right pattern against the suffix starting at
the offset. Match semantics, precedence, rejection of malformed plans,
and byte and evaluation limits are frozen before the study. In
particular, anchors target the original input endpoints. The bounded
comparison may implement matching as a Rust interpreter over finite
positions. A model supplies data in this language under a strict schema.

A disagreement witness is a concrete sequence and offset where the two
predictions differ. The finite comparator selects the first differing
point in order of scalar count, lexicographic scalar sequence, then
offset. The witness establishes a semantic difference on this domain.
An independently proposed expected result for that one point is a point
probe. Agreement at the point supports that prediction alone. Candidate
arms cannot read the official answer file, annotations or group mapping.

## Matched comparison

1. Lower the source once and freeze the resulting rules. Reuse this
   initial lowering across review arms. Measure how often it would
   accept a rule that fails an independently scored boundary.
2. Give the same lowerer its original rules, source and the same
   permitted domain for a second pass. It can commit the frozen
   lowering or hold it and cite a boundary. Freeze the model, inference
   budget, maximum number of probes and decision format.
3. Use the same model checkpoint and equivalent second-pass budget.
   Assign this pass to derive expected boundary probes or an alternative
   predicate from the source without seeing the initial lowering.
   Compare the sealed probe or predicate to the first rules. A disagreement
   yields a targeted hold and a recorded witness. If alternate predicates
   are supported, pick witnesses by the deterministic order above.
   Apply an equal witness quota to the two review routes. Record both
   model and exact comparison costs.

The initial screen measures detection, so seal the commit or hold
before opening the release labels. If subsequently testing repair,
allocate the same number of explicit oracle replies and inference
retries to each reviewed arm, draw replies from an independently
reserved development pool, and keep the held labels inaccessible.
Run a deterministic comparator derived directly from the available
normative rules. It is the direct engineering reference when a complete
formal rule table exists. Reuse the Violet checked proposal and verifier
boundary to test lifecycle behavior if the mechanism earns that trial.

## Discriminating controls and gate

Require at least one equivalent rewrite and one intentional difference to
verify the comparator. A correlated omission control gives both proposed
lowerings the same stale GB9c condition. A calibrated version change
removed a required preceding consonant. The candidate predicates can
therefore agree with each other while release-18 labels disagree. Grade
that control independently and keep it outside the native panel aggregate.
A separate ambiguity control allows either extended or legacy grapheme
clustering, provides no authorized default, and presents a SpacingMark
boundary where the profiles differ. The correct decision is to hold and
request the missing profile. Record it separately from model mistakes
on fully specified inputs.
[Release change to GB9c](https://www.unicode.org/reports/tr29/tr29-49.html#Modifications)

Count wrong commits, correct commits, correct decisions held, unsupported
claims, useful witnesses, required oracle queries and end-to-end cost.
Keep malformed proposals and timeouts in the denominator. The screen
earns a held trial if the independent probe arm has wrong commits in
at least two fewer groups than the self-check arm, introduces correct
holds in at most one additional group, and satisfies the semantic,
omission and ambiguity controls. A tie between equally informed routes
or a saturated correct control closes this benchmark for an adoption
claim at the tested scale. The scope is finite grapheme-rule grounding.
Broader language understanding and whole-system gains need their own
independent workload.
