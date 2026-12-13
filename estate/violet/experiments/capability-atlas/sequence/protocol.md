# XSum sequence likelihood and middle-layer output projections

The primary endpoint is the zeroed-minus-baseline change in teacher-forced
bits per UTF-8 byte on each intact source prefix. Evaluate each pretrained
release separately. Prespecify a degradation when the byte-weighted change
is positive and at least six of eight article deltas exceed 0.000001 bits/byte.
Call the change greater than the matched sham only when the byte-weighted
zeroed-minus-sham change is positive and at least six of eight article deltas
exceed the same threshold. Retain negative, positive and tied cases. The
threshold controls numerical ties; the counts are descriptive for this panel.

## Inputs

Use the [official XSum test parquet](https://huggingface.co/datasets/EdinburghNLP/xsum/resolve/7d4d486c2f8ef850b1a11aead99b894ff3dd7da9/data/test-00000-of-00001.parquet)
at dataset commit `7d4d486c2f8ef850b1a11aead99b894ff3dd7da9`, SHA-256
`224e9dbc6fed987759c1954603b43cb280b8d475d78893779130aa707d967ed7`.
Project only article IDs and documents. Exclude the first 16 test rows and
their IDs, which were eligible for earlier Violet studies. In stored order
take the first two unique IDs from each article byte-length bin
[256, 512), [512, 1024), [1024, 1536), [1536, infinity). Use the lower
endpoint of the bin as its prefix cap, discarding any incomplete UTF-8
codepoint at that boundary. The first article per bin goes into shard one;
the second goes into shard two. Order each shard by ascending cap.
No article text or reference summary is needed in the tracked repository.
Source overlap with either model's pretraining is unknown.

GPT-2 and Mamba-130M run the checkpoint revisions, file hashes, tokenizers,
BOS conventions and backend options pinned by the
[existing offline runner](../../intelligence-modules/other/run.py).
Use FP32, six intra-op threads, one inter-op thread, no cache, and the
shared 1,024-token position cap. Calculate loss from the full vocabulary
with FP32 token cross-entropy and a FP64 sum of token NLL. Analyze the
same scored bytes for both releases. Use a batch of one article with one
32-position model warmup for each state. The models load once per shard
and their warm forward time excludes preparation and loss reduction.
Assign at most four articles to a worker, with a 55-second command budget
per invocation. The shared worker enforces its standard 16 GB, CPU-only
policy. Record model parameter count, file and edited group sizes, update
time, timed forward wall and process CPU, worker elapsed and memory peak.

## Weight intervention

Use the lower middle sequence-mixer output projection
`transformer.h.5.attn.c_proj.weight` in GPT-2 (768 × 768, Conv1D
input-major) and `backbone.layers.11.mixer.out_proj.weight` in Mamba
(768 × 1536, Linear output-major). GPT-2 projects the merged attention
heads into the residual stream and has a separate bias, which stays live.
Mamba projects the gated scan output into its residual stream and has
no projection bias. GPT-2's separate feed-forward path remains live. Both
edits test the outbound learned linear contribution at one selected
boundary. The branches differ in mechanism, parameter count and residual
architecture. No attribution to individual parameters or feature meanings
is identified by this edit.

Clone the original projection and assign an all-zero matrix for the target.
For the matched sham, perturb that same matrix by adding a signed permutation
of its original elements. In storage order, roll its original matrix by
one element on both axes and apply a checkerboard sign with the first
element positive. This matches the intended Frobenius norm of the zeroing
perturbation and touches the same parameter group. It preserves the original
matrix as an additive component and can affect native performance. Validate
that all coordinates changed in both states and that their FP64 measured
perturbation norms agree within one part per million. Hash contiguous
little-endian FP32 matrix bytes per state and restore the original from the
clone. Require identical original and restored matrix hashes and all restored
scores within 0.000001 bits/byte before interpreting the arm.

Execute baseline, zeroed, sham and restored on shard one. Reverse the order
of zeroed and sham on shard two. Use the same text and model entry point
for all four. Reload and replay shard one in fresh processes for numerical
agreement within 0.000001 bits/byte for every score and exact agreement
for tensor and token hashes. Keep all main and replay measurements.

## Context intervention

Alongside canonical prefix likelihood, score the same late suffix with
the original early context and a rotation of its two earlier chunks.
Split the UTF-8 prefix just before the last ASCII space strictly before
each of one-quarter and one-half of the byte cap. Encode each of the
three fragments once with the same tokenizer. For intact context use
fragment order A, B, C and for rotated context use B, A, C. Validate that
each decoded concatenation returns the corresponding bytes. The suffix C
has identical token IDs, byte count, positions, and within-suffix preceding
tokens in both arms. The early token multiset is fixed. Compute the canonical
full-prefix score on the ordinary whole-prefix tokenization, reusing the
intact forward call only when the full token IDs are identical.

Define context benefit as rotated minus intact suffix bits/byte. The
descriptive interaction is baseline context benefit minus zeroed context
benefit. Report the same interaction for sham and all signed article
differences. Rotation changes early order, proximity and the prefix/suffix
join. Effects belong to this perturbation and this workload. Overall
GPT-2 vs Mamba scores and costs compare these releases and CPU backends,
which differ in tokenizer, training, depth and implementation.
