# CLadder development comparison with matched direct and hosted models

Terra independently graded each arm on the same 14 public questions. Twelve reference answers were Yes and two were No. The causal operator consumed only the benchmark's background, given information and question. The direct Qwen models received the same source evidence and used their registered yes/no token-score decision. Luna Low received the hosted prompt under the frozen whole-response yes/no parser. Invalid and missing decisions stayed in the denominator. [Original operator comparison](causal-development.md) · [H2 methods](../h2/README.md)

| System or control | Correct | Format or execution detail |
| --- | ---: | --- |
| Finite causal operator | 13/14 | One invalid decision |
| Association-only operator | 10/14 | Three invalid decisions |
| Always Yes | 12/14 | Descriptive class-frequency check |
| Always No | 2/14 | Fixed control |
| Qwen2.5-Coder 0.5B direct | 2/14 | Predicted No on all 14 |
| Qwen2.5 1.5B Instruct direct | 9/14 | Valid on all 14; zero of two No references correct |
| Codex Luna Low | 0/14 | Thirteen format-invalid responses and one valid, incorrect No |

The causal operator beat always-Yes by one correct answer on this panel. The poor hosted score chiefly measures a response-format failure under this comparison contract. The questions were selected for development and share a skewed answer distribution. They do not establish a held-out advantage for this operator or a ranking of general reasoning ability.

The independent grade digests were `2d62753c4695ef55a16f92e45214525a8f05895d4edc09b7d9fa44c0477334e4` (0.5B), `b36146f3df9b17849c066847fada9ddca911263fb7201783ad333167b5525203` (1.5B), and `a4450fad7486900c05f442957029ea34c17b08d82c9f11bba0510045045d6b4c` (Luna). [Independent verification](../verification/README.md)
