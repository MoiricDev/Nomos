# Exact room-history decoding exposed a judgment bottleneck

Five concrete room histories distinguished all 13 development rules.
The independent checker verified the minimum over all 2,930 bounded
histories. The history-based model condition matched five of 24
published CleanUp World rules. Direct selection from the same deck
matched 11, and native five-neighbor retrieval matched 15.
[Protocol](cleanup-compiled-protocol.md)

| Method | Correct | Wrong admissions | Holds |
| --- | ---: | ---: | ---: |
| Native retrieval | 15 | 9 | 0 |
| Luna Low with formula deck | 11 | 0 | 13 |
| Luna Low with room histories | 5 | 3 | 16 |
| Histories with probe agreement required | 2 | 0 | 22 |

The history condition gained two cases and lost eight against direct
selection. It gained two and lost 12 against native retrieval. Both
comparisons missed the preregistered advancement threshold. The full
development deck contained a rule equivalent to the published reference
on all 24 cases. Both model arms used the same marked instruction and had
one isolated call per case. All 48 calls delivered.

## Why five questions were enough for exact judgments

Each history gives a yes or no for every rule. A set of histories
distinguishes the deck if every pair of rules differs on at least one
answer. The 2,930 histories collapsed to 48 distinct nontrivial partitions.
All 194,580 sets of four partitions were checked. The best separated
12 classes, so five were necessary within the tested universe.

Eighteen pairs differed at just one of the chosen five positions.
Three wrong admissions each came from a single incorrect base answer.
Five calls lacked a usable seven-bit response and 11 well-formed
responses had no matching base signature. Requiring both extra probes
to agree with the decoded rule withheld all three wrong admissions and
three of the five correct admissions. The history arm answered 19 valid
probe pairs and agreed with both source answers on ten. Only two
displayed pairs changed the source rule's answer when their order varied.

For the fixed basis, the smallest extension that **detects** any single
bit error adds three histories. Exhaustive checking found no one- or
two-history extension. The three-history extension has minimum Hamming
distance two. The two case-specific probes left the distance at one
on all 24 displayed sets. A distance-two signature is a mathematical
property of the extension. Its effect on model accuracy remains open.

## Decision and scope

Retain the compiler as a way to generate exact distinguishing examples
and audit typed rules. Keep it out of the primary proposal path under
this evidence. The tested deck spans the published rule on every held
case, so a small direct readout can test proposal quality with the same
typed output. Formula equivalence was checked with Spot 2.16.3 over
four Boolean room predicates. The minimum-search claim applies to the
bounded history universe, and the model grade measures agreement with
published annotations on this closed deck.

FabricO11y records 2331–2337 bind enrollment, projection, the independent
minimum check, grading, hosted calls, sealing and the mathematical
supplement. [Machine-readable evidence](cleanup-compiled-result.json) ·
[Previous allocation test](cleanup-arbitration-result.md)
