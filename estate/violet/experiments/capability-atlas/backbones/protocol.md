# Cross-checkpoint weight protocol

## Population

Use the 21 catalog checkpoints in the verified inventory and the released
Mamba checkpoint in its supplement. This fixes 22 native files and 2,686
tensor entries. Exclude the supplemental local CRAM edit. Verify both index
digests and each referenced manifest digest. The native file identities come
from those manifests. Verify the full native file hashes again for every
numeric comparison input. Inspect no result from this protocol before freezing
it. Run the comparison in the shared CPU service with its 16 GB cap.

## Exact joins

Compare every unordered file pair. The strict join requires the same full
native locator (including key types), shape, and dtype. An exact match also
requires the same SHA-256 over native logical bytes. Count entries and scalar
elements on each side and identify absent names, incompatible signatures,
compatible changed bytes, and compatible exact bytes. Negative matches under
this test measure absence of literal matches. For separately serialized keys
or version-dependent wrappers the audit compares source-backed pairs below.

Also index same-shape, same-dtype, same-digest occurrences across files using
complete equivalence classes with their checkpoint and key. This detects
identical bytes under other names. It supplies a content observation only.
Report finite constant tensors, known buffers or auxiliaries, and unknown
roles separately from finite nonconstant floating parameter candidates.
A candidate is a heuristic based on a weight/bias/embedding or known parameter
key with no audited buffer or auxiliary role. It supplies no trainability
history. Scalars and constant vectors are counted in their own class.
Hash equality ignores tensor storage layout only after logical C-order
serialization by the inventory. Keep storage exact-view aliases and
source-declared tied paths separate from mere same-content groups. Remove the
first two duplicate types in a second count, with digest/shape/dtype equality
required before omitting any physically stored key. Inventory identities
remain by serialized entry. Treat a declared tie with differing bytes as a
separate serialization detail. Do not treat a missing tied head as an independent
unmatched parameter.

## Numerical coordinates

Numeric results are distances between released arrays under the pair-specific
coordinate map. Double precision sums accumulate squared norms, their dot
product, and squared direct differences in bounded chunks. Report
||right-left||/||left|| and cosine with the left release as reference, native
byte equality for shape- and dtype-compatible compared slices, and exact
coordinate equal counts. A zero denominator gives null. Retain per-tensor
counts, declared components, component aggregates, and unaligned entry and
scalar totals. Handle known runtime aliases separately without using them twice.
Keep separately serialized extra head weights out of distance measures even
if their exclusion from canonical entry counts fails the digest condition.

- GPT-2 → Coconut, GPT-2 → CODI, Coconut → CODI. The Coconut and CODI cards
  identify GPT-2 as base. Coconut reconstructs and extends the GPT-2 vocabulary
  using three appended entries. CODI constructs the same architecture, resizes
  by three and optionally wraps PEFT target modules. Compare homologous block
  and norm weights and biases, position embeddings, and the first 50,257 token
  rows only. Drop the audited prefixes and CODI base-layer wrappers. Exclude
  mask buffers and compare the embedding once. Exclude special-token rows even
  for the two derivatives. For F32 → BF16 pairs also cast the left values to
  BF16 by round-to-nearest-even and measure exact matching bits plus the residual
  to that cast. This cannot establish the upstream initialization commit or frozen
  state during training.
- CODI adapter factors. Use all released low-rank A/B pairs aligned to GPT-2
  Conv1D projection targets. The public GPT-2 GSM8K-Aug recipe specifies rank
  128 and alpha 32. Use (32/128) * transpose(B @ A) for those released factors
  under that recipe. Report relative norms for the update alone, and GPT-2 and
  Coconut distances against stored CODI base plus the update in floating point.
  Include component-level projection and adapter norms and source identity.
  Keep the standalone latent projection separate. This arithmetic is not a
  merged model artifact and confirms no behavioral effect.
- Qwen2.5-Coder-Instruct → Open-dCoder. Configs and released custom Qwen2 module
  establish same layer roles and sizes with different attention operation.
  Match native names and compatible dimensions for attention, MLP and norms.
  Admit only the contiguous token row prefix justified by identical token IDs
  and strings including declared added tokens. Exclude padded and extra token
  IDs and separately serialized head. Treat this as coordinate distance between
  released peers. The Open-dCoder card identifies Qwen2 architecture and does
  not establish initialization from this pinned instruct release.
- NCM. For each same-task tokenizer/generator pair check that the generator
  has no serialized VQ-VAE subtree or frozen tied head codebook matrix.
  The upstream code keeps the frozen VQ-VAE in a tuple and tied head codebooks
  as nonpersistent buffers. XSum and TinyStories specify tied codebook heads.
  Easy Sudoku specifies untied heads. They share a runtime dependency and have
  no source-backed same-stage parameter map. Report the exact-join observations
  for those files. Do not calculate their cross-stage distance, or distances
  between independent learned quantizer coordinate systems across tasks.

## Checks

Exercise key/path and dtype collisions, aliases versus identical unaliased
values, normalization mapping, sliced token rows, zero norms, bit equality
versus BF16 cast equality, and LoRA update orientation. Independently replay
the exact map using an all-pair checker and the numeric reductions with a
separate binary64 reducer and Low-Rank Gram identity. Reconcile all registered
parameters to explicit matched, partial, and unmatched totals including known
aliases. Fail on input identity drift, duplicate or ambiguous keys, unsupported
numeric coordinates, or incompatible dimensions. Keep raw tensors local.
