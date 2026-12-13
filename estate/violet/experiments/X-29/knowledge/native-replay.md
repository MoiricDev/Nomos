# Forecasts, graph rankings and graph solutions

Sol ran the released LeWM, CRAM and EBR checkpoints on their existing native panels. Terra independently recomputed the following measurements from frozen predictions. The panels reuse previously evaluated examples. Their denominators describe the fitted checkpoints, task interfaces and interventions used here.

| Component and task | Independent result | Design implication |
|---|---|---|
| LeWM, step-40 prediction on 24 logged PushT training-corpus clips | Mean embedding error was 0.00444610 with LeWM and 0.04068244 with persistence. LeWM had lower error on all 24 clips. The recorded action sequence ranked first, including any tied first ranks, on 2 of 24 clips. | Future-state prediction and choosing an action require separate evaluations. A closed-loop goal test remains open. |
| CRAM, 32 supplied graph-coloring solution pairs | The native energy ranked the edge-valid option ahead of its corruption on 32 of 32 pairs. Zeroing the tested component gave 23 of 32. The independent scorer verified validity against the edges. | The result supports ranking supplied alternatives on these graphs. Finding a coloring from scratch needs a separate test. |
| EBR, generation of graph colorings | Both tested native depths produced valid colorings on all four graphs. The zero-component control produced no valid colorings. | Four graphs establish a repeatable small example. A larger disjoint panel would be needed to estimate transfer. |

The independent result SHA-256 is `a94575f922eae126e998ba3d22b6ac3affdba84de948ee90c15229a5a887e796`. The scorer was pinned at `1eb29fd4`. [Specialist protocol](../specialists/protocol.md) · [Independent verification](../verification/README.md)
