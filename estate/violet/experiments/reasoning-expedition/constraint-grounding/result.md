# A shared interpretation error can survive an exact comparison

The Unicode 18 grapheme rules supplied an executable case of two
readings that agree with each other and still produce an incorrect
result. The Rust reference matched every published boundary. Giving
the reference just the preceding version's Indic rule led to ten
incorrect breaks. All ten fell under the rule that changed. Two
identical copies of that outdated rule agree across the whole test
domain. A single independently labeled boundary is enough to refute
both copies on that input.
[Experiment protocol](protocol.md) · [Unicode 18 rule change](https://www.unicode.org/reports/tr29/tr29-49.html#Modifications)

| Interpretation | Differences from the published extended profile |
| --- | ---: |
| Unicode 18 extended | 0 |
| Unicode 18 with the previous Indic rule | 10 |
| Unicode 18 legacy profile | 83 |

The publisher supplies the break marks. The study used all 851
distinct scalar sequences from 853 published rows and scored all
3,053 distinct offsets, including 1,351 interior boundaries. Independent
grading checked the agreement of original literal marks and comment
marks, removed two duplicate sequences, and compared the frozen
predictions under an identical unlabeled input order.
[Official Unicode 18 conformance tests](https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakTest.txt)

The outdated rule is an injected fault. Both Indic variants used the
same Unicode 18 properties. The two published profiles legitimately
differ, including at 39 marks whose current result is governed by the
spacing mark rule. An input that allows either profile without choosing
one requires a scope decision. That is a reason to hold the action.
[Unicode 17 rule](https://www.unicode.org/reports/tr29/tr29-47.html#Grapheme_Cluster_Boundary_Rules)
· [Extended and legacy profiles](https://www.unicode.org/reports/tr29/tr29-49.html#Grapheme_Cluster_Boundary_Rules)

## Where this changes the architecture

Keep three facts distinct in Violet's checked handoff. A second reading
provides a comparison. A concrete sequence and offset can demonstrate
disagreement. An independent source of expected behavior can resolve a
disagreement or expose a mistake shared by both readings. A missing
authority decision remains an unresolved requirement in the journal.

This qualifies the native labels, finite comparator inputs and seeded
controls. Natural lowering errors and the comparative effect of model
review remain open.
For implementing the published Unicode rules, the direct deterministic
reference already saturated this suite. The model comparison is a
diagnostic for requirement interpretation. The original paired Violet
integration remains unqualified.

## Reproduce

Use Rust 1.100.0 and the three version-pinned Unicode property tables
listed in the protocol. The isolated reference receives only those
files and scalar sequences. Input lines contain bare hexadecimal Unicode
scalars. The output contains a bit for every offset, with one for a
break. The three modes are extended, legacy and a Unicode 17 Indic
rule over the Unicode 18 properties. Use the official test file after
sealing predictions.

```sh
rustc +1.100.0 --edition=2024 -O reference.rs -o reference
./reference --extended GraphemeBreakProperty.txt DerivedCoreProperties.txt emoji-data.txt < inputs.txt
```

The one-core reference worker took 0.60 seconds including input
projection, Rust compilation and three isolated executions. The
separate scoring worker took 0.20 seconds. These are local process
times. The executable and all input and prediction files reproduced
byte for byte from the same source. [Machine-readable evidence](result.json)
