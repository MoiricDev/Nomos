# X-17 · Paired Rust trace embeddings did not advance

Both learned representations chose the behavior-changing near miss on every held case. The paired embedding route and the equally sized trace-reconstruction route each scored **0 of 192** in all three seeds. Sixteen exact execution probes correctly selected 103 equivalent programs and abstained on 89 indistinguishable cases. Exhaustive execution distinguished all 192. [Frozen protocol](protocol.md) · [Machine-readable result](result.json)

| Held route | Correct | Abstained | Wrong |
| --- | ---: | ---: | ---: |
| Source token overlap | 0 | 0 | 192 |
| Matched numeric trace reconstruction, each seed | 0 | 0 | 192 |
| Paired nonlinear trace prediction, each seed | 0 | 0 | 192 |
| Direct 16-probe comparison | 103 | 89 | 0 |
| Full 81-input oracle | 192 | 0 | 0 |

The held set had 32 cases in each of six unused guard-slope families. The independent checker compared all 124,416 native outputs from 1,536 generated Rust functions against a separate arithmetic implementation. It verified all 512 equivalent pairs and a finite-domain witness for every near miss. No complete behavior or source string was reused across case groups. The model saw only frozen source strings at inference. There were no exact-one-input differences in this generator release.

The paired route tied reconstruction at zero verified gain. The family bootstrap lower bound was zero. On the 89 held probe collisions, both models picked the wrong candidate in every seed. Direct probes abstained on those cases. In training, 124 of the 256 near misses already shared all 16 target outputs with their anchor. Incomplete trace coverage limits what that target can distinguish. It does not account for the entire result because both learned routes also missed every held case where the 16 probes gave a counterexample.

The fitted training views were numerically distinct. Every source encoder produced 768 distinct vectors on the 768 training programs. The paired source participation ranks were 1.87–1.99, below the frozen threshold of two. Reconstruction reached 2.21–2.35. On this cohort, both learned routes followed the same ranking as token overlap. The comparison isolates this combination of source encoder, paired objective and trace sampling. It does not establish a result for other program domains or full JEPA models.

All six fits used 3,000 parameters and 864 updates each. The six fits and both prediction splits finished in 1.44 seconds on one physical CPU core, including the sandbox boundary. The separate optimized native harness build timed out at 140 seconds. An unoptimized compile then verified the same generated sources and inputs. The first independent score report double-counted descriptive baseline totals. The corrected grade keeps the original frozen predictions and reproduces byte for byte in the bounded worker. Both the timed-out build and the superseded score are retained.

Signed FabricO11y rows 2031–2035 cover the fixture, native timeout, native pass, six fits and independent score replay. The private compressed evidence archive contains the exact fixtures, outcomes, projections, weights and grading artifacts. Its 1,598,311 bytes hash to `bfaa5afae793edd64af72787ccdf35c75f2e904238950aa1900ad477da4885b1`. The previous [public EquiBench qualification](../qualification/result.md) remains a separate benchmark-design result.
