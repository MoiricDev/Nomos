# SmolVLM-256M-Instruct on public CoGenT images

The native model completed all eight public development decisions. The
qualification frame is four valA and four valB scenes, using the first
question by official ID for each image. The H1 raw-image development frame
contains the same eight original PNG byte sequences, exact questions and
targets. H1’s structured prompt carries the same question tokens. Match
readback SHA-256 is
`54813482b069d8a3bcb9892463959142fa563e87cc418763900c1ee8b46112ea`.

The checkpoint is the Hugging Face release at
`d039ab0d4b9311b617e8ffec1d06c8464364aeb3`. Its published LFS identity matches
the 513,028,808-byte weights file, SHA-256
`74dea5904032e5ae99a2e0eef5179e6ac0f1dedc3ab0c7c2a5d4d387c843203e`.
The model card identifies The Cauldron and Docmatix as training sources.
The Cauldron lists CLEVR and CLEVR-Math training subsets. Exact CoGenT scene
overlap with the checkpoint’s training set remains unknown. This public panel
also exposes the control evaluation to valB.
[Model card](https://huggingface.co/HuggingFaceTB/SmolVLM-256M-Instruct/blob/d039ab0d4b9311b617e8ffec1d06c8464364aeb3/README.md) · [The Cauldron revision](https://huggingface.co/datasets/HuggingFaceM4/the_cauldron/blob/847a98a779b1652d65111daf20c972dfcd333605/README.md)

## Public development score

| Split | Exact | Valid | Frozen trainA answer prior |
|---|---:|---:|---:|
| valA | 3/4 | 4/4 | 0/4 |
| valB | 4/4 | 4/4 | 0/4 |
| Overall | 7/8 | 8/8 | 0/8 |

The independently scored predictions meet the predeclared first gate.
The four image-only intervention decisions are recorded as a separate gate.
The independent Rust readback used the frozen predictions, keys and prior
listed below. Its result SHA-256 is
`1cc2f38a85296c4a227e1e9eccf7c9dbeeb2d099cb1544abf557e1110e7da284`.
Its worker receipt SHA-256 is
`88b7340bc79c235557511c0a3dac145b40cb4c65211d62325f81032d3c4e1cdb`.
The scoring worker recorded revision `ee3a6cc28adbb99129f86390b688ce597462a31a`.
The scorer file SHA-256 is
`b2aeb66a5a7c48f038dfc7adb7dddd7860f6aa35b1f8a40cf9dfc57deb3d8723`.

## Native execution

| Measure | Observed on this panel |
|---|---:|
| Original image resolution | 480 × 320 |
| PNG bytes per decision | 182,932–201,847 |
| Complete text request bytes per decision | 164–235 |
| Vision-input shape per decision | `[1, 13, 3, 512, 512]` |
| Visual tokens per decision | 832 |
| Distinct processed image-tensor SHA-256s | 8 |
| Generated tokens per decision | 3–4 |
| Batch-one wall seconds, minimum / median / maximum | 20.000 / 21.247 / 21.855 |
| Sandbox command wall seconds, including startup | 172.342 |
| Bounded inference worker wall seconds | 173.731 |
| Candidate process peak RSS | 3,077,524 KiB |
| Whole worker cgroup peak | 3,658,616,832 bytes |
| Terminal inference or timeout failures | 0 |

Inference reused a single FP32 model on four physical Intel i7-10750H cores
with Torch 2.8 CPU, Transformers 4.51.3, Python 3.12 and Pillow 12.2.0. Individual
decision timing covers original image read and decode, preprocessing, generation
and tensor hashing. The sandbox reported that `cpuinfo` could not read
`/proc/cpuinfo`. Generation completed with zero cgroup memory-limit or OOM events.
The first 120-second queue reservation expired before worker startup. The
second reservation ran panel staging followed by inference. Staging read
699,960 official trainA answers and recorded the unconditional mode `no`
(167,461 occurrences), the frozen answer prior. The stage worker took 19.444
seconds and peaked at 6,760,120,320 bytes, separate from inference.

## Evidence

Frozen runner source is `584effb8340069dddb52c98b825fd08b9a4e872d`.
Evidence is under `/data/violet/x29-runs/visual-control`. These paths are
relative to that archive.

| Artifact | SHA-256 |
|---|---|
| `model-manifest.json` | `c34f26f74770ddd8877342b668e554c5ba43d251c9232252faeb11e7c07d72f3` |
| `dev/input/cases.jsonl` | `3111a6e398e00080e0a5ac82025e70adddca6adbedcb79dc7a92cfc203a59f52` |
| `dev/keys.jsonl` | `1af0032ff3596de4483333fb1af478dfe47cdf056b7420c36b67a35df0143bb0` |
| `dev/prior.json` | `9036000e81aa24c649c7a0345e0c36b8af712b013cb8d009e6c8a3013e4822d1` |
| `run-01/predictions.jsonl` | `25ea458b6692545a3a709b1b7753b72c171e96cb58672e7e91dd2cf31eb52fab` |
| `run-01/inference.json` | `1559db45348b5e24d2b6da368420f75da1f4abe43bacb2fda3e8ebda9ccabe13` |
| `stage.worker.json` | `43a8a826861ef46d5b72b02ed1df8b8c1708afb46be0b6eaca8b627d972fcfb8` |
| `run-01.worker.json` | `3ef743c38b94851d5d83a85675f1355e78b073c084f8f66e12d00d0226c69eab` |

H1’s local raw-image control scored 3/8 on the exact overlap (valA 1/4,
valB 2/4). Its typed rules enabled scored 0/8 with either evidence rendering
and the corresponding disabled settings each scored 1/8. These counts come
from the same eight original questions and images. The overlap subset is
already part of H1’s public development and supplies one comparison.
Aggregate readback SHA-256 is
`1094e2998a3e7d56f2a72e9252c984bde887586e8139bd7b6c5a12653b7e3dab`.

Fabric reported stage `87baca73-abcb-570c-be1c-22974d4e7aff` and
inference `8c1451f3-4969-5fd0-80d2-5e974a1718b6` with confirmed Spindle
custody and query visibility. The inference and independent score workers both exited successfully.
