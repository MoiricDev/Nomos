# Public CLadder development

The 14-question development sample spans ten graph topologies. One story supplied the public development text. All development story roots are excluded from official confirmation. Custody retained the independent case keys, source shape and label counts. The causal candidate and Qwen comparator received only each question's visible `background`, `given_info` and `question`.

| Arm | All 14 | Rung 1 | Rung 2 | Rung 3 | Invalid |
| --- | ---: | ---: | ---: | ---: | ---: |
| Causal | 13/14 | 4/4 | 6/7 | 3/3 | 1 |
| Association | 10/14 | 4/4 | 4/7 | 2/3 | 3 |
| Fixed `no` | 2/14 | | | | 0 |
| Qwen2.5-Coder-0.5B-Instruct | 2/14 | | | | 0 |
| Qwen2.5-1.5B-Instruct | 9/14 | | | | 0 |

The sample contains 12 `yes` and two `no` labels. The independently graded causal, association and prior table has SHA-256 `a38f291abf73617a3b22032155ef25e3ce0789b2b2c92a3fd3c87585ddf08bc2`. The coder comparator made 14 `no` decisions and thus reproduced the predictions of the fixed prior. It qualified transport. Development provided no evidence of answer discrimination by that checkpoint. The additional 1.5B Instruct comparator ran the same question projection and choice operation, used byte-identical tokenizer data and the same chat template, and emitted 11 `yes` and three `no` predictions. Median per-case time was 1.83 seconds and peak worker memory was 9.27 GB. Independent grading confirmed 9/12 correct `yes` decisions and 0/2 correct `no` decisions, for 37.5% balanced accuracy. Correctly submitting the development majority answer on every case would give 12/14. These controls establish transport and give no qualifying evidence of general causal discrimination. The checkpoint and its five runtime files are frozen in [the model pins](qwen-instruct-pins.json). [Official Qwen release](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct/tree/989aa7980e4cf806f80c7fef2b1adb7bc71aa306)

The alternated execution order replay was byte-identical to the first frozen result. Six hand-derived semantic checks passed in both bounded runs. The development score qualifies the local candidate for prospective evaluation under the declared scope. The small, label-imbalanced development set cannot establish performance on untouched stories.

| Frozen local evidence | Identity |
| --- | --- |
| Development projection | `ba57780bdb62371ee914b41ac348097cf395618b984b552b3a34e11516380ff5` |
| Initial execution revision | `d06b42692ba395893e6c14ebad797fc7a5351151` |
| Counterbalanced replay revision | `30fd8cc820c8b358e22e0acbc2f02d2915abcc8d` |
| Initial and replay predictions | `ef08f6e127d0e69f2c1821d941295f190871b5d34861e5387d0fa823b412a6de` |
| Qwen coder predictions | `69c3470984a693a3ad1f6b187ef039679cca23dc7b35ce34735b5d7d095832f3` |
| Qwen Instruct predictions | `2aec570b4658310006c8b036f30763cad7e897b883602da4a7ecc6bf4606aa11` |
| Independent Qwen Coder grade | `2d62753c4695ef55a16f92e45214525a8f05895d4edc09b7d9fa44c0477334e4` |
| Independent Qwen Instruct grade | `b36146f3df9b17849c066847fada9ddca911263fb7201783ad333167b5525203` |
| Fabric development run | `a163c161-e6cd-573a-9715-11ae9203b47d` |
| Fabric counterbalanced replay | `103e1fea-7e97-50a5-bbf7-45887000bb11` |
| Fabric Qwen coder run | `e4eedf0a-7120-5393-8b95-1b5118dfc6d1` |
| Fabric Qwen Instruct run | `379b6f21-78ae-598d-860e-b814e54fede7` |

## Finite SCM public checks

The [five public inputs](finite-public-development.jsonl) use explicit mechanisms and independently worked probability comparisons. The solver answered 5/5. Association-only answered 3/5. The causal arm recovered the two distinctions in the confounded model. Its `P(Y=1|do(X=1))=0.45` is below `P(Y=1|do(X=0))=0.55` despite the increased observational conditional probability. Conditioning on the same unit's factual `X=1` raises the counterfactual probability under `do(X=0)` to `0.83`, above the `0.55` population query. Changing the outcome mechanism reverses the intervention comparison while retaining the direction of association.

The fixture's expected outputs are `yes`, `yes`, `yes`, `no`, `yes`. The third case contrasts same-unit with population action. The fifth uses factual mediator evidence to constrain the shared disturbance. Both observed and fresh-population comparisons can be reproduced with the conditional probabilities in the fixture. Frozen prediction digest `465b408a1b4231c14cbb189f967f1de5d068f9d04b7b2e9e58797e531e8853ff`.
