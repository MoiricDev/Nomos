# XSum sequence likelihood and projection weights

Across eight new-to-Violet XSum source prefixes, Mamba-130M averaged
**0.965627 bits per byte** and GPT-2 averaged **1.012102**. Mamba had lower
loss on six of eight articles. The exact same 6,656 UTF-8 target bytes were
scored with the released tokenizers, yielding 1,511 and 1,493 native tokens,
respectively. Prefix caps were 256, 512, 1,024 and 1,536 bytes, with two
articles per cap. Possible overlap with pretraining is unknown.
[Input manifest](inputs.json) · [Pinned releases and protocol](protocol.md)

## Projection edits

| Model | Baseline | Zeroed | Matched sham | Restored | Zeroed − baseline | Zeroed − sham |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| GPT-2 | 1.012102 | 1.026536 | 1.038967 | 1.012102 | +0.014434 (8/8 positive) | −0.012431 (2/8 positive) |
| Mamba-130M | 0.965627 | 1.000878 | 0.992271 | 0.965627 | +0.035251 (8/8 positive) | +0.008608 (6/8 positive) |

Values are bits per UTF-8 byte. Each model crossed the frozen degradation
criterion against its own baseline. Mamba cleared the sequence study's
**descriptive** sham criterion of a positive weighted effect and at least
six positive cases. Its +0.008608 bits/byte missed the atlas-wide +0.01
effect floor, and its raw one-sided sign-test p of 0.14453125 missed the
0.05 threshold even before the family-wide Holm adjustment. GPT-2's
weighted effect pointed in the opposite direction. Neither H10 nor H11
qualified as a statistically supported directional finding in the atlas
family. Sham increased GPT-2 loss on seven of eight articles and Mamba
loss on eight of eight. The Rust replay reads both original
Safetensors and independently reproduces the SHA-256 of the original,
zeroed and signed-permutation sham matrices. Restoration reproduced the
original matrix hash and all native scores in each process. A fresh-process
replay reproduced all scores, token hashes and state hashes across
four articles per model.

- **GPT-2** stored `h.5.attn.c_proj.weight` and loaded it at
  `transformer.h.5.attn.c_proj.weight`. The edit covered all 589,824
  FP32 coordinates (2,359,296 bytes) in the output projection of the
  sixth attention block. Its bias and separate feed-forward branch remained live.
- **Mamba-130M** stored and loaded `backbone.layers.11.mixer.out_proj.weight`.
  The edit covered all 1,179,648 FP32 coordinates (4,718,592 bytes) in
  the bias-free projection of the twelfth gated selective-scan block.

The perturbation targets the learned linear output at one block in each
release. The two architectures send different internal quantities through
these boundaries. The edit tests the contribution of each whole matrix to
likelihood under this panel and this sham. It leaves the meanings of
individual coordinates and the role of other layers unresolved.
[Per-article effects, state hashes and timings](result.json)

## Context order and CPU costs

Rotating two chunks of early context increased baseline loss on the
identical late suffix in all eight cases for both models. Across 3,353 suffix
bytes, the penalty was **+0.072661 bits/byte** for GPT-2 and **+0.078636**
for Mamba. Zeroing the projection reduced the rotation penalty by 0.007108
and 0.003142 bits/byte, respectively. GPT-2 showed a reduction on six of
eight articles and Mamba on five of eight. The sham also changed the penalty
by −0.001424 and −0.000809 bits/byte, respectively. This paired control
changes the order and adjacency of the early chunks while holding suffix
token IDs and positions fixed within each model. In all cases the intact
fragment encoding reproduced the canonical whole-prefix tokenization.

| Model and local CPU backend | Parameters | Checkpoint file | Canonical baseline forward wall / process CPU | Main worker peaks |
| --- | ---: | ---: | ---: | ---: |
| GPT-2, eager attention | 124,439,808 | 548,105,171 bytes | 1.663 / 9.752 s | 606,949,376–894,234,624 bytes |
| Mamba-130M, sequential selective scan | 129,135,360 | 516,567,560 bytes | 7.305 / 43.552 s | 542,130,176–1,325,326,336 bytes |

The forward totals cover the eight unedited canonical calls, excluding
load and scoring. Whole-worker peaks include loading and all intervention
states in each shard. The CPU comparison describes these specific releases,
FP32 implementations and sequence lengths. Training, tokenizer, depth and
backend differences remain confounded with architecture.

Raw source-only inputs, predictions, identities and worker receipts are
under `/data/violet/public-models/capability-atlas-01/sequence`.
[Replay procedure](replay.md)

The [separate WikiText-2 transfer](transfer/README.md) retested the native
projection-versus-sham contrasts on 16 Wikipedia articles.
