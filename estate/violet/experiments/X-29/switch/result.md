# Sparse routing and dense reconstruction on eight C4 records

Both released checkpoints filled the same gaps in the same eight English C4 validation passages. For every position, the model saw the preceding correct target tokens. We scored the probability of the correct next token as well as whether it was the model's first choice. Both systems ran in FP32 at batch size one on the same CPU worker. [Comparison protocol](protocol.md) · [Frozen logits digests, timings and per-row losses](result.json)

| Released checkpoint | Parameters loaded | Exact first choices, all targets | Exact first choices, lexical targets | Mean negative log likelihood, all / lexical |
| --- | ---: | ---: | ---: | ---: |
| Switch-Base-8 | 619,339,008 | 128/208 | 79/152 | 2.627 / 2.606 |
| T5 v1.1 Base | 247,577,856 | 122/208 | 74/152 | 2.404 / 2.740 |

Switch picked five more lexical tokens correctly. Dense T5 placed more probability on the correct answer when the span markers and end tokens counted. Thus the choice of metric changes which checkpoint leads. A masked lexical token can stand for part of a word. Eight related token groups give little evidence about other domains.

The bounded worker took 10.37 seconds and peaked at 3,194,740,736 bytes across the sequential arms. Switch's first forward took 0.245 seconds, compared with 0.160 for dense T5. The serialized batches were eight passages of 116 encoder and 26 decoder positions per model. Each checkpoint had its own training history. This comparison measures the two released systems together with their CPU implementations.

A second pass recorded routing inside six encoder and six decoder layers. Across eight examples, all 5,568 encoder and 1,248 decoder token-layer assignments reached their selected experts. No assignment was dropped by the native capacity limit on this batch. The instrumented logits matched the original output byte for byte. This measurement explains how much work reached each expert on these inputs. Higher batch sizes or longer inputs could change the distribution. [Per-expert assignments and repeatability](routing.json)
