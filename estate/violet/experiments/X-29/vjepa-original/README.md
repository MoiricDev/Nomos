# Original V-JEPA on four public SSv2 clips

This diagnostic uses the publisher's original 224-pixel ViT-L/16 target encoder
and separate 174-class SSv2 attentive probe. The released evaluation path
samples two 16-frame segments at a configured stride of four and applies
three spatial crops per segment. The attentive head sees both segments for
each view, and the evaluator averages the three probability distributions.
[Publisher source and weights](https://github.com/facebookresearch/jepa/tree/51c59d518fc63c08464af6de585f78ac0c7ed4d5)
[SSv2 evaluation configuration](https://github.com/facebookresearch/jepa/blob/51c59d518fc63c08464af6de585f78ac0c7ed4d5/configs/evals/vitl16_ssv2_16x2x3.yaml)

The four source clips are the same public validation videos used in the
V-JEPA 2 diagnostic. Both arms use identical spatial preprocessing. The
ordered arm uses the released deterministic segment selection on these
four short videos. Its overlap and padding produced identical segments on
three clips and a one-frame offset between segments on the longest clip.
There were 8 to 15 distinct sampled indices per ordered segment. The repeat
arm fills all temporal slots with the original video frame identified by slot
7 in the earlier fixture and keeps both segments and all three views. Decord
decodes both arms. The label key stays outside the offline candidate. The
publisher evaluates with accelerator autocast. This four-clip CPU diagnostic
uses float32 and serializes the six encoder views to bound working memory.

The candidate requires both publisher archives to load their declared
tensor mappings strictly. The trusted runner binds the local bytes of those
archives, exact source revision, answer-free clip projection and dependency
wheels. Each of the four queue admissions runs a complete ordered/repeat
pair using one four-core bounded worker. Source hashes, sampled indices,
preprocessed view hashes, aggregated encoder hashes and top-five class
indices are kept in frozen predictions for independent comparison.

## Independent score

| Condition | Top-1 | Top-5 |
| --- | ---: | ---: |
| Chronological source frames | 1/4 | 1/4 |
| Single source frame repeated | 0/4 | 0/4 |

The independent grader used the public SSv2 validation labels held outside
the sandbox. It verified the same source video and anchor digests for all
four pairs. Every pair produced different raw-frame, transformed-pixel and
encoder-feature digests. This readback checks recorded outputs and does not
recompute the encoder. The intervention changes both motion and available
visual content. These results describe four fixed development clips.
[Independent score and digest checks](readback.json)

The score SHA-256 is
`7711f8ac0de73b69fb1b5cc1e5940b97cc006adfcb523950d5288e6f364a4a9a`.
The independent reader revision was
`bc7494d4c031bf14522c734032a9d996b23c42cf`, source SHA-256
`b3feb8b8135d2fd4621bc5d604886e8c201cbf093e2b8e07a6e9fb6601890052`.
The reader's worker receipt SHA-256 is
`d746f974875d185622135e48f83d7b1454e4d172e3b6fae744775b5302c909b2`.
The signed independent canonical row is **1771**. The four inference runs
are canonical rows **1763, 1766, 1767 and 1770**. Each query returned complete
coverage. [Fabric readbacks](fabric.json)

## Execution and provenance

All four pairs completed on four physical Intel i7-10750H cores under the
shared CPU worker. The eight decisions used Python 3.12, PyTorch 2.8 CPU,
Torchvision 0.23.0 CPU, and Decord 0.6. Candidate timing includes the
processor, release encoder and head, and tensor hashing. Sandbox timing
also includes model initialization and decoding. Worker time adds archive
verification and harness overhead.

| Measurement | Observed range |
| --- | ---: |
| Ordered condition time | 36.512–43.989 s |
| Repeated-frame condition time | 36.677–40.291 s |
| Sandbox time per pair | 76.868–88.763 s |
| Worker time per pair | 87.534–100.289 s |
| Worker cgroup memory peak per pair | 1,043,943,424–3,583,504,384 bytes |

The first attempt stopped before inference because Decord expected a
`PATH` variable. Candidate revision
`348d2ac5c3b208b0a61e55bfa3dcf589e88fb32e` gave it only the isolated
interpreter directory. All four pairs ran at that revision. The initial
startup failure remains available as signed Fabric row 1764.

The local archive is `/data/violet/x29-runs/vjepa-original`. The source
clips and the grading key are in the separate `video-control/dev` archive.
The sandbox receives only the selected clip and answer-free projection.

| Artifact | SHA-256 |
| --- | --- |
| Backbone, 5,143,105,394 bytes | `0cd3bfce97d04891a31eac70d573ef94f423d858a6b0dc0b3ddf5f8d00b33fe4` |
| SSv2 probe, 144,930,283 bytes | `904b1a6ee7411b61e5d9d0bffa3708a3e2731d2c4c473f2f3d09d039afde40d0` |
| Asset manifest | `d0aa63e3a8e75f4d72b00e6180add55a24064a9be2f82ed166bc62fa56249c2c` |
| Answer-free clip projection | `a96c1a63996d844252ff48f81f7c359160d766143ae5758f5cfb3bcdfa463d28` |
| Frozen prediction manifest | `71263e87aa453ba32c21145a183951a57a974f4b0478c4d86c59e2479c974d00` |

[Publisher assets](asset-manifest.json) · [Per-clip content commitments](predictions-manifest.json) · [Canonical Fabric readbacks](fabric.json)

For a bounded replay, use the frozen source in a private worktree and an
unused receipt path and output directory. The final input argument before
the output directory selects the fixed clip index 0 through 3. The candidate
timeout is 230 seconds per pair.

```bash
archive=/data/violet/x29-runs/vjepa-original
flock -w 3600 /data/violet/x29-runs/queue.lock workflow/run-cpu \
  --physical-cores 4 --receipt "$archive/replay-00.worker.json" -- \
  python3 -B experiments/X-29/vjepa-original/run.py \
  "$archive" /data/violet/x29-runs/video-control \
  d0aa63e3a8e75f4d72b00e6180add55a24064a9be2f82ed166bc62fa56249c2c \
  a96c1a63996d844252ff48f81f7c359160d766143ae5758f5cfb3bcdfa463d28 \
  348d2ac5c3b208b0a61e55bfa3dcf589e88fb32e 0 "$archive/replay-00"
```
