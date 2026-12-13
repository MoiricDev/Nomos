# V-JEPA 2 on four public SSv2 validation clips

The official V-JEPA 2 ViT-L/16 checkpoint and its released SSv2 classification
head completed both conditions on four genuine validation clips. Each source
ID appears in the released validation annotations and is absent from the
released training annotations. A 16-frame chronological sample and a
16-frame repetition of sample frame 7 use the same 174-class head and input
tensor shape. This panel is a single-view CPU feasibility measurement.
Exact exposure during broader encoder pretraining remains unknown.
[Meta checkpoint](https://huggingface.co/facebook/vjepa2-vitl-fpc16-256-ssv2/tree/4aa02df83918538fc21cfaf576382fa20e489a80) · [Qualcomm dataset release](https://www.qualcomm.com/developer/software/something-something-v-2-dataset)

The Qualcomm media and label download endpoints returned HTTP 403 on HEAD.
The pinned public mirror supplied the first original archive part and the
validation, training and class annotations. The archive part and annotation
files were verified against that mirror’s published LFS and Git identities.
The checkpoint’s full 174-label order matched the mirror’s label table.
Byte equality between the mirror’s archive and Qualcomm’s current endpoint
remains unverified.
[Pinned SSv2 mirror](https://huggingface.co/datasets/morpheushoc/something-something-v2/tree/bc4a6e2b1c32e0b3608baf1d1a837b582f0057a8)

## Independent score readback

| Condition | Top-1 | Top-5 |
|---|---:|---:|
| Sixteen chronological frames | 3/4 | 4/4 |
| Sample frame 7 repeated sixteen times | 0/4 | 0/4 |

The independent reviewer checked the eight frozen predictions against the four
public validation labels. All four pairs matched their decoded source RGB hash
and produced different native encoder digests. The subsequent bounded scoring
worker reproduced both totals and counted four changed top-1 predictions. Ordered
visual evidence helped on this small matched panel. The repeated-frame intervention removes the other
selected frames and changes temporal content together. Its result describes
that intervention on these clips.

## Measured execution

| Measure | Observed |
|---|---:|
| Source RGB resolution | 427 × 240 |
| Processor tensor shape | `[1, 16, 3, 256, 256]` |
| Encoder output shape | `[1, 2048, 1024]` |
| Video seconds per clip, minimum / median / maximum | 9.880 / 10.031 / 10.344 |
| Single repeated frame seconds per clip, minimum / median / maximum | 9.979 / 10.132 / 10.406 |
| Candidate sandbox seconds including startup | 85.442 |
| Inference worker seconds | 88.705 |
| Peak process RSS | 2,012,648 KiB |
| Peak worker cgroup memory | 2,376,331,264 bytes |
| Decisions sealed | 8/8 |

The run used Python 3.12, Torch 2.8 CPU, Transformers 4.57.6,
Torchvision 0.23.0 CPU and four physical Intel i7-10750H cores. Timing begins
after the earlier fixed FFmpeg 8.1.3 decoding and sample selection. The
processor, encoder, attentive pooler, classifier and evidence hashing ran
inside the inference timing. The release’s classifier bypasses the latent
predictor. The first queue reservation was deferred before launch to admit
a primary visual run. The requeued workload used the same frozen input and
source. The inference runner and in-worker receipt record exit 0 and the
complete eight-row output. The launcher stopped before it wrote the outer
`service_exit` field. The original receipt and systemd readback are retained.

## Evidence

The frozen source is `5d25a844dc3a7bc0e5f46fd504bd1915bc9b9dba`. Paths are
relative to `/data/violet/x29-runs/video-control`.

| Artifact | SHA-256 |
|---|---|
| `model/model.safetensors` | `35aeab96e8513d9cc60ee08c1642dd121c86452c926ce3599b3317896a320396` |
| `model-manifest.json` | `633f4dcfc8ea66105c16d8f05bc747877ce6214a16a08a186c5d08f9bed31984` |
| `public-provenance.json` | `f832208a839f7c876780ce848a706294d02df03ca01ea7a819e9aae7e4786b21` |
| `dev/projection.json` | `6e1a433c1c487439f76dd27056bf17113a0d592d102cf31a6b09b632e29c26ad` |
| `dev/input/clips.json` | `3b6f87d20c829d40d0fce651e3e332aed6452a3d676dbfca4e79d95c45f40c21` |
| `dev/keys.json` | `f0bcecd2a3a3b6e5bd82c5efd6c86bbb0851ce3c9999b7395a16696cd7f268e4` |
| `run-01/predictions.jsonl` | `1c9a99348602bfcd6cdfd0a2e9add4f1e7d103ba15a159a9f208b66b978b4ce8` |
| `run-01/inference.json` | `71675ff82467d645eae23b30259fcdf98470be896362061136da5bcd4de6b2e0` |
| `run-01/systemd-readback.txt` | `4b2a48c138afa724145f2d2611899bd6f3eb85e18c8b3e47886f36a29e7ec1e1` |
| `stage.worker.json` | `8f9fcb8a2000c26f32f111bf3604c6a45ba6deb8238de21b3d691a160ace3b5b` |
| `run-01.worker.json` | `8c3bd7b6af3a23b809492dd4d27bd7d191ccdd8de5f302e38e0f4f65ae0b0bd8` |
| `run-01/score.json` | `2d5f8ac2386526554fb72cef2a8ceff0211186da4977f6677fb8da9cab5c04b4` |
| `grade.worker.json` | `1ac9ff2e46268d2d40984a035de3197cebc25419f13ac8fc7453d90b0de6c1a0` |
| `independent-video-readback.json` | `5b92e69b9ac965507032aa81f1fe1dec318f974520a9fd89105106e7e58e8650` |

Fabric confirmed stage report `86596d3e-da8b-5110-a5c6-30ed432e57ce`.
The original inference report was rejected because its launcher receipt lacks
`service_exit`. The frozen predictions, worker result and independent score
readback bind the native execution to the verified fixture.

The first score-only queue reservation expired before startup. Its retry read
the same frozen predictions and keys and scored them in 0.064 seconds. The
grade report `9f70d22c-8480-5bad-83f3-0b4b1900fdf2` is pending Fabric custody.

The released isolated Fabric service accepted the same bounded grade and
scientific evidence as `composite-v1.worker.x29-vjepa2-grade-01`. It returned
canonical ID `1501` with complete query coverage. The canonical record SHA-256
is `1fccfcc3f0cf27ba6b6a20493719cff8e346558a00c33bc73577a1bbbec6e551`.
The query receipt SHA-256 is
`f58f7b4336c326e42f160d711176661af8d88bebb975d4f8f1790e70b60a9f89`.
The original inference receipt remains available with its missing outer field.
