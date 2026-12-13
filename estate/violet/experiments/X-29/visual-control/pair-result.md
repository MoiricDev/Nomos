# SmolVLM-256M-Instruct crossed-image qualification

The earlier independently scored CoGenT panel contained eight official
image/question units and yielded 7/8 exact, 8/8 valid, valA 3/4 and valB 4/4.
The frozen trainA mode scored 0/8. The second check uses two new question pairs
from the pre-reserved valA image bank and the same SmolVLM checkpoint, Python
inference, image processor, greedy decoding and short-answer instruction.

The 24 retired valA images (indices 8–31) contain 240 official questions.
The scan found zero pairs with an exact question string and program signature,
distinct source images and distinct official answers. The initial natural-pair
stage failed before candidate inference. The diagnostic rerun expired before
worker startup. An official program then validated each exact unchanged source
question against its original image and a second original image within the same bank. The program reproduced the original
answer and yielded a different valid answer on the crossed image. Models
receive the same source question text in both cases and only the source PNG
changes. The original annotations and program remain grader-side.

| Exact source question | Published family | Original valA index | Crossed valA index |
|---|---:|---:|---:|
| 178 | 0 | 17 | 9 |
| 147 | 65 | 14 | 8 |

The independent custodian retired the source families and reachable program
skeletons at verifier `39c3fd1f` before inference. The official staging worker
matched that pre-call identity preview exactly and recorded all four original
PNG digests. This crossed-image diagnostic measures local sensitivity to
visible image evidence on these public units. The original panel used public
valB and the checkpoint's published training mixture includes CLEVR-family
examples. The four additional calls use only the retired valA bank.

## Qualification outcome

| Pair | Valid | Exact | Predictions changed | Pixel tensors changed |
|---|---:|---:|---|---|
| Question 178 | 2/2 | 1/2 | No | Yes |
| Question 147 | 2/2 | 1/2 | Yes | Yes |

The model produced four valid answers and two exact answers. Both pairs fell
short of the requirement for two correct answers. The pixel tensors changed
within both pairs. For question 178 the model repeated the same answer across
images. For question 147 the answer changed and only one prediction was exact.
The second gate failed, so this model remained ineligible as the local H1
raw-image direct comparator. The 7/8 score on untouched original questions
and images remains a separate public development observation.

One frozen generation ran for each of the four original PNGs. The bounded
inference worker exited successfully in 103.768 seconds with a cgroup peak of
3,900,727,296 bytes. Candidate peak RSS was 3,079,664 KiB. Batch-one case wall
time ranged from 23.371 to 27.338 seconds with a median of 23.794 seconds.
The complete text request occupied 178–180 UTF-8 bytes per decision and each
separate source image occupied 183,040–204,647 bytes. The model and processor
consumed the same exact question bytes within each pair.

## Evidence

The crossed implementation pin is `1533062d3839de3c41c559da487dcdb75ca532e7`.
Paths are relative to `/data/violet/x29-runs/visual-control`.

| Artifact | SHA-256 |
|---|---|
| `natural-pair-availability.json` | `6e6a3a1566e4009183a23a3b53f36f82d27698fd94ff4cdf9fe9298a94f6e212` |
| `pair-stage.worker.json` | `dc3f24c989d5b5f98e7904ac815a9c7e2cd074532c656c2c064e1e4ffdf2c484` |
| `crossed-retirement-preview.json` | `54daa8fe4e6cc494292d487e53b7e234a9f15ca9194047a61b76643262d704a5` |
| `crossed-dev/retire.json` | `5e8b31cd6acdd36381570c7e54edb3a4429d079316315219b80d52c580120e30` |
| `crossed-pre-call-readback.json` | `78a86861cb06d7d86f38235198f4bf1d210b2652d45f01f5e7df9ef6256d86ae` |
| `crossed-dev/input/cases.jsonl` | `1be724560d2ec23acf2c18ce3516844f65dda116e531223c5fd54a3078b0b98f` |
| `crossed-dev/keys.jsonl` | `404ca6820bd2c17994be32e83da2bf39f3615fe608c89bcb667267cf1b09d272` |
| `crossed-stage.worker.json` | `91f480c014488dbbb417acfcb33d3c8c5c0486480959fa0d3deaf9ea97cbf6ed` |
| `crossed-run/predictions.jsonl` | `7455f92638b1c1e48cf4ffd2c5fa2f78da8c374ba2bf9f15d7a3abedd76a06a5` |
| `crossed-run/inference.json` | `c59c2fb3c48e55fafb6f86972bdcdee6b33c4439c526b939932347670a18d59b` |
| `crossed-run/score.json` | `3843b8e921121abf37b0804719f6baf547cb25d8300cf478f9edda2f80c735aa` |
| `crossed-run.worker.json` | `92574a7a89d52cc96be536213987aee9a917deb47e81a612659b25307b25e36a` |
| `crossed-grade.worker.json` | `7c83905c6397a6d79a80280914a649ed0dec6938a0b27ec9f3899667ee47e6f7` |

The original negative stage is visible through Fabric run
`fcc34c59-7a44-586c-8778-dd01749dc98e`. The successful crossed stage took
4.867 worker seconds and peaked at 1,379,147,776 bytes. The isolated Fabric
record is visible at canonical ID `1516` with complete query coverage.
The isolated service also returned canonical ID `1537` for native inference and
`1536` for the bounded scorer, with complete query coverage in each receipt.
The passing worker statuses record completed executions. The score artifact
records the failed scientific admission decision.

The independent bounded readback confirmed 1/2 exact on each pair. It checked
matching question hashes and distinct original PNG, processed tensor and gold
answer identities. Its aggregate SHA-256 is
`abb107865d87ff0e620fa4ebb1106092b7920fb82838cf22e19c6ec8cfa8053f`
and the readback worker receipt SHA-256 is
`2157cec9daa7faccc10d98cb48659973616b5adcd298c73ed90eeba28e5e56ec`.
The independent execution recorded source `6ed41956005777e6ada09945bf173cdc3971dd6c`.
