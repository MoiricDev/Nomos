# SmolVLM-256M-Instruct on 96 original CoGenT inputs

The fixed descriptive comparison attempted all 96 custodian-released original
PNG and question assignments in twelve eight-case blocks. Ten blocks completed
and sealed 80 answers for primary grading. Blocks 01 and 02 reached the frozen
240-second native cap. Their raw output files preserve seven and six complete
rows respectively. Sixteen slots remain unavailable to the primary and three
have no complete emitted row even in the raw output. Each block was enrolled
once. The primary denominator is 96. The separately authorized supplementary
readback also uses 96 and requires independent structural validation of every
raw prefix row before it can count.

The existing model and prompt passed the original eight-case format and
accuracy screen and scored 2/4 on the crossed-image check. The latter failed
pairwise admission, so the 96-case source run is an unqualified descriptive
arm. Its inputs contain only the exact original question and original RGB
pixels plus the fixed short-answer instruction. The independent custodian
verified all 96 original question-to-image bindings, prepared the frozen
transport and retains the opaque answer mapping.

## Independent scores

| Readback | Source split | Assigned | Delivered and valid | Exact | Unavailable |
|---|---|---:|---:|---:|---:|
| Primary | valA | 32 | 28 | 19 | 4 |
| Primary | valB | 64 | 52 | 34 | 12 |
| **Primary** | **Overall** | **96** | **80** | **53** | **16** |
| Supplemental | valA | 32 | 32 | 23 | 0 |
| Supplemental | valB | 64 | 61 | 38 | 3 |
| **Supplemental** | **Overall** | **96** | **93** | **61** | **3** |

The independent scorer validated all thirteen fully emitted timeout rows
against the original enrolled slots, question and PNG identities, completeness
and fixed answer vocabulary. The supplemental count adds eight exact answers.
The frozen trainA answer mode scored 0/96. The two descriptive results keep
all assigned slots in their denominators and retain the failed crossed-image
admission decision. The source split and object-shape breakdowns are preserved
in the independent aggregate.

## Delivery and compute

| Measure | Observed |
|---|---:|
| Full / timed-out blocks | 10 / 2 |
| Promoted primary rows / assigned | 80 / 96 |
| Complete raw prefix rows in the timed-out blocks | 13 |
| Summed bounded worker time | 2,214.454 seconds |
| First worker start to final worker finish | 2,714 seconds |
| Queue waiting across reservations | 525.340 seconds |
| Queue reservation expiries | 0 |
| Emitted case wall seconds, minimum / median / maximum | 19.836 / 20.583 / 88.524 |
| Maximum worker cgroup peak | 3,889,700,864 bytes |
| Maximum process peak RSS | 3,105,284 KiB |
| Assigned original PNG bytes, minimum / maximum | 170,377 / 210,639 |
| Total assigned original PNG bytes | 18,268,833 |
| Emitted complete text bytes, minimum / maximum | 127 / 229 |
| Emitted complete text bytes, total | 16,030 |
| Source resolution | 480 × 320 |
| Native vision input tensor | `[1, 13, 3, 512, 512]` |
| Visual tokens per emitted decision | 832 |

The watcher used the existing CPU launcher and model on four physical cores
per block and yielded the shared queue between blocks. Batch-one case time
includes PNG loading and decoding, visual preprocessing, greedy generation,
and evidence hashing. Worker time also includes interrupted work in the two
non-promoted blocks. Text requests were bounded to 32 KiB after rendering,
with original PNGs supplied separately. Each generation was capped at twelve
new tokens. The launcher accepted at most 128 KiB of candidate stdout per
block. Watcher exit status 1 reflects incomplete primary delivery across the
fixed denominator. All twelve attempted block and failure records are retained.

## Frozen evidence

The checkpoint was the same release used in both earlier gates, model revision
`d039ab0d4b9311b617e8ffec1d06c8464364aeb3` with weights SHA-256
`74dea5904032e5ae99a2e0eef5179e6ac0f1dedc3ab0c7c2a5d4d387c843203e`.
The candidate and launcher source is `1533062d3839de3c41c559da487dcdb75ca532e7`.
The watcher source is `6eda39eb985b7f17f6a32c3d9cb5ec015bc86d36`.
[Official checkpoint](https://huggingface.co/HuggingFaceTB/SmolVLM-256M-Instruct/tree/d039ab0d4b9311b617e8ffec1d06c8464364aeb3)

| Artifact | SHA-256 |
|---|---|
| Custody `cogent-source-release-v1/manifest.json` | `4d81e6b37033e79f70380f4334d8841a65d509308fffe15b3664f2dd6db9dcf2` |
| Native `descriptive-96-v1/outputs.json` | `4cb7c4a0e4586507b2bfa4b218a01dc6d196f40164794c9aba98d371712000bd` |
| Native `descriptive-96-v1/resources.json` | `ce08cce8d76865cb5ae7304d1460f71f1541e92c1e6dadc3ba181e767edeae8e` |
| Native `descriptive-96-v1/collect-resources.py` | `2179aadfaf5e9220f21f64f8f12162d95772826ca8251d3d8cc8bbdb4c85664b` |
| Independent `descriptive-96-independent.json` | `da5559efa0da0a563eb197cec08e7e466a76879a94568c0cbe1394e9bb541e8c` |
| Independent `descriptive-96-independent.worker.json` | `3f3b4178ae5a28afbcdcc6706050d7376eb4c8384451c8a039f27c451fb2b51a` |

These artifacts are under `/data/violet/x29-runs/visual-control`. The twelve
terminal worker reports are query-visible in the released isolated Fabric
service at canonical IDs `1747`, `1754`, `1755`, `1765`, `1768`, `1769`, `1772`,
`1773`, `1774`, `1777`, `1778`, and `1779` in block order. The resource receipt
binds the original media, observed request sizes, worker receipts, and exact
frozen stdout. The bounded independent grader recorded source
`ae62423b5beb6226c7100a83164f770f5fbf3d21` and exited successfully in
0.114 seconds.
The exact grader file SHA-256 is
`5d254f4b9c0bea34f0560a98300d162ba4f798ee17a890533eaf2746644137b8`.
Its released isolated Fabric report has canonical ID `1787`, report
`385120be-be0d-55ac-a408-370bb18fa8e5` and record SHA-256
`864903e75600b1bf34340808e3eb4557f73661b13c318e451ef0cbb5c7eb69e0`.
