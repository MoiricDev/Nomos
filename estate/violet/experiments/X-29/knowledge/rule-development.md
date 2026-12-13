# What changes when a rule engine can already see objects?

Violet ran the fixed first version of its rule engine on three public development panels. An enabled operator could abstain. Abstentions and invalid executions counted as incorrect. Each system received the same information within its comparison. The privileged CoGenT condition supplied the benchmark scene graph, including objects and attributes. The ordinary CoGenT condition supplied the original image. Flat and typed encodings agreed on all 698 matched encoding checks.

| Native development task | Rules off | Rules on | Local general control |
| --- | ---: | ---: | ---: |
| ConceptARC, all test grids correct for one task | 0/16 | 0/16 | 0/16 |
| COGS sentence to exact meaning | 82/84 | 72/84 | 82/84 |
| CoGenT original image and question | 5/16 | 4/16 | 7/16 |
| CoGenT privileged object description and question | 8/16 | 16/16 | 10/16 |

Giving the executor the objects helped considerably on this image panel. It abstained on every ConceptARC task. It also abstained on 12 COGS items. The gains on artificial changed-rule checks therefore have to be interpreted alongside the native failures.

The local executor replayed all 1,745 native and diagnostic submissions with byte-identical predictions. A separate Rust scorer agreed with every per-item correctness decision. The independent score digest is `32191a3feae0f9b558ea762c6a3ccb1eddf0c664723614da7e12ee4c02f75e8e`. The three benchmarks evaluate different units and have different denominators. [Rule engine and data](../h1/README.md) · [Custodian and independent scorer](../verification/README.md)
