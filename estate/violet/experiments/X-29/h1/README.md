# H1 rule transfer

The local development matrix crosses flat and typed evidence with the rule
operators enabled and disabled. A separate task-native heuristic control shares
the source projection. Each decision starts a new candidate process in the
offline Bubblewrap sandbox. The sandbox sees the executable, the public request
on standard input and, where applicable, the training-only COGS artifact or
one original PNG. Gold answers stay in the evaluator key. The runner enforces
the 32 KiB request, 8 KiB submission and 120-second deadline budgets. It freezes
predictions and records wall time including sandbox startup.

## Candidate and controls

| Input | Enabled | Disabled | Local general control |
|---|---|---|---|
| ConceptARC | Enumerate a bounded ordered library of coordinate transforms, palette maps, crops, masks, connected-component selectors, divider rules, box fills, projections, counts and scales. Select the first rule consistent with every task-local demonstration and execute it on the three held-out grids. | Transfer changes from the most similar same-sized demonstration. | Use a consistent color lookup if one exists and otherwise apply the same direct analogy. |
| COGS | Induce indexed predicate and argument-role tuples with a recursive noun and verb phrase parser. Execute the tuples to emit the released logical-form syntax. | Fill slots in the most frequently observed exact lexicalized training shape. | Permit a same-length position template with up to two mismatched shape tokens. |
| CoGenT | Compile the sentence to a typed tree of set operations, attribute queries and count/attribute comparisons. Resolve unique reference objects during execution. | Answer from the leading attribute constraints and query type. | Permit first-match attribute answers for ambiguous filters. |

For COGS all arms see the identical training-only artifact. It fits the
lexicon and position templates to the official train split, with primitive
records supplying lexical defaults. The controlled generalization endpoint
requires the independent official generalization selection.

CoGenT has two separate inputs. The raw stratum uses a fixed local component
segmenter, color/silhouette/material heuristics and projected position from the
same original PNG bytes. Pixel perception is necessarily tentative under
occlusion, neutral shades and specular lighting. The oracle stratum uses
released object attributes and relation adjacency. The candidate source paths,
prompt and runtime receive neither released functional programs nor labels.
Both representations of a stratum expose the same fields. COGS and CoGenT
token arrays preserve the ordered surface tokens, and the parser normalizes
separator whitespace.

The general control is a local heuristic. It establishes a development
comparison against task-native alternatives. Hosted Codex Luna Low and any
separately qualified learned direct vision comparator require separate admission.
The Rust binary shares an execution entry point and dispatches to distinct
dataset-specific solvers.

## Disjoint public development frame

- ConceptARC uses the lexicographically first task from each of the 16
  concepts, with one prediction for all three queries.
- COGS uses the first 84 official development sentences. The entire official
  development split is excluded at confirmation custody.
- CoGenT uses validation image indices 0–7 in each of A and B and the
  lowest-index official question for each scene. Both strata use the same scene
  and question IDs and are scored separately.
- Generated controls include grid palette permutations with fixed background and
  horizontal reversal, a grid no-op/color-rule contrast, COGS separator
  whitespace and an active/passive/argument-swap triplet, and CoGenT synonym
  substitutions and count contrasts on the identical image. Each transformed
  case groups with its original root.

Score the three grids exactly for each ConceptARC root, the COGS logical form
exactly after whitespace normalization and the CoGenT answer string exactly.
Maintain the denominator for failed, malformed and abstained calls. Development
uses descriptive summaries and paired control checks.

## Reproduce

Use archives unpacked under a private staging directory and create fresh
worker receipt and output paths. Source pins for the native datasets are
recorded in the [source inventory](../../reasoning-expedition/source-pins.md).

| File | SHA-256 |
|---|---|
| ConceptARC pinned source tar | `f3208d8491528921349ba166cd954d923b9c73ba011412de48c4f03875166980` |
| COGS train.tsv | `220b3804b562c0156ee986eff1bdd15c27e52142549362a64f57baf86e304c78` |
| COGS dev.tsv | `ab66388a309c7ac1ad210c781a6a0ce12281a9ef24619a12422a752cef61bc21` |
| COGS gen.tsv | `d013d9eee0bafc153f8decc85f42814ac97260f84964d980e1e2b84577b82361` |
| Official CoGenT v1.0 full ZIP (24,719,655,191 bytes) | `f4aae453dceb4a190948948c45173d7f7c328fcd4e19c83297e08823164b90c3` |
| Official CoGenT v1.0 no-images ZIP (110,502,280 bytes) | `1b3a7de7624e4204cea9eb91c9125ebcebea8e92a9088606f6114ab39cedb9e5` |

Build the `candidate` Cargo tree with Rust 1.100.0, edition 2024, using
`experiments/local-benchmarks/candidate_build.py build`. Pass the pinned
dependencies staged by `cargo +1.100.0 vendor --locked --offline <vendor-dir>`
and select binary `violet-x29-h1`. The baseline external prerequisites for
official inference are listed in the
[H1 protocol](../../reasoning-expedition/rule-transfer.md).

From the Violet root, submit these commands to the bounded CPU worker in order.

```sh
lane=experiments/X-29/h1
stage=/data/violet/x29-runs/h1
python3 -B "$lane/fit_cogs.py" "$stage/COGS/data/train.tsv" "$stage/cogs-model.json"
python3 -B "$lane/dev_frame.py" "$stage" "$stage/dev" --variants
python3 -B "$lane/run_lane.py" "$stage/build/violet-x29-h1" "$stage/cogs-model.json" \
  "$stage/dev/requests.jsonl" "$stage/frozen" --images "$stage/dev/images"
python3 -B "$lane/score_dev.py" "$stage/dev/keys.jsonl" "$stage/frozen" "$stage/scored"
```

The development frame accepts `--cogs-count 3000` for the full development
split. Keep replay runs on the same frozen input hashes when comparing
prediction digests. Scope result records and retain terminal worker receipts
with their exact source revisions.

Frozen replay uses the 96 selected native PNGs and the 64 development PNGs
with their bound manifests and the no-images archive. The retained PNGs
were verified against the full release at the pinned archive digest.
Building a new image census or a new development panel requires downloading
the full v1.0 ZIP and checking its SHA-256 from the table above.
[Official CoGenT release](https://cs.stanford.edu/people/jcjohns/clevr/)

## Recorded results

- [Initial development and matched hosted probe](runs/r1/README.md)
- [Development repair, independent comparison and selection](runs/r2/README.md)
- [Native source diagnostics and complete denominators](runs/native-source/README.md)
