# X-17 · Public equivalence benchmark qualification

EquiBench provides published equivalent and inequivalent program pairs. This qualification screens the three Python Online Judge categories for two source-only shortcuts and for exact repeated sources across roots. It checks whether the archive supplies the execution inputs or traces required by X-17. The full X-17 study asks whether learning from paired program and execution-trace representations improves semantic retrieval under a fresh family split.

The [EquiBench paper](https://aclanthology.org/2025.emnlp-main.1718/) describes pairs derived from accepted or incorrect Online Judge solutions and from variable renaming. Accepted pairs in these categories reflect the judge's reported results. They are empirical labels for the benchmark, not an exhaustive proof over all inputs. [Published data](https://huggingface.co/datasets/anjiangwei/EquiBench-Datasets)

## Frozen check

Use every row from the three small official Python JSONL files in release `620244852a8bf20614265647ab751219dfc35094`. Group separately by category and publisher `problem_id`. Require one equivalent and one inequivalent pair per group and byte-identical anchor source. If this shape fails, record the actual structure before changing the evaluator. Record positive wins, ties and negative wins under two untrained rankers. Each chooses which companion is more similar to the shared anchor.

- Byte 3-gram overlap uses set Jaccard on the full UTF-8 bytes.
- Token overlap uses multiset Dice. Scan the bytes for grouped ASCII identifiers, grouped ASCII digits and singleton non-whitespace bytes. This is a reproducible lexical control.

The comparison tests only rank order within the two alternatives. It does not apply a selected threshold or fit on the labels. Report exact source strings occurring under multiple roots or categories and shared anchors across category pairs. Such collisions require linked groups if used across a held-out family boundary. The inventory also counts whether the row fields supply any expected direct execution input or trace field. No submitted programs are executed during qualification.

This comparison is diagnostic for benchmark design. It leaves the latent objective, reconstruction control, behavioral oracle, training, and model-run gates open.

## Handling blank companions

The first run stopped on an assumed nonempty-source requirement. The upstream data includes blank negative companions. Retain every group in the primary descriptive counts, report empty and whitespace-only sources by label side, and add a matched nonblank-row sensitivity analysis. Both lexical similarities are defined for empty strings. The amendment changes input handling and adds diagnostics while preserving both original ranking rules and the full denominator.
