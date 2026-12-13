# Cross-checkpoint weight map

The comparison uses the 22 native releases already admitted to Violet's
public-model inventory. The population includes every stored tensor, parameter,
and buffer, counted by serialized entry. Native inference behavior, task
performance, and training causality are separate questions. The
[protocol](protocol.md) fixes the coordinate maps and the accounting rules.

## Findings

All 231 unordered pairs cover 2,686 stored entries. Among 589
literal-name, shape, and dtype compatible nonconstant floating parameter
candidate comparisons, zero complete tensors shared bytes. The full
cross-name content index found five equivalence classes across releases.
They consist of EBR constant head tensors, two TRM recurrent-state
initialization buffers, and NCM tokenizer codebook-hit buffers. The alias
audit identified four separately serialized keys with declared runtime ties
and identical content. Each remains visible in the native inventory.

| Released coordinates | Compared entries | Compared scalar elements | Relative Frobenius | Cosine |
| --- | ---: | ---: | ---: | ---: |
| GPT-2 → Coconut | 148 | 124,439,808 | 3.7811% | 0.999285 |
| GPT-2 → CODI stored base | 148 | 124,439,808 | 0.1691% | 0.999999 |
| Coconut → CODI stored base | 148 | 124,439,808 | 3.7871% | 0.999284 |
| Qwen2.5-Coder-Instruct → Open-dCoder | 290 | 493,789,952 | 102.3250% | 0.639611 |

**CODI.** Every aligned base scalar equals its GPT-2 counterpart after
round-to-nearest-even BF16 conversion, including the original 50,257 token
rows. The 0.1691% native-precision distance disappears with that
conversion. The source recipe's rank-128 updates cover 48 projection
matrices. They have 20.074% relative Frobenius norm across those matrices
against the stored CODI base, with 14.51% in fused attention input
projections, 18.28% in attention output projections, 22.65% in MLP input
projections, and 21.98% in MLP output projections. The six standalone
latent projection tensors and three appended token rows sit outside the
base comparison. This isolates the released adapter from precision effects
in the base comparison.

**Coconut.** Every mapped tensor differs from the FP32 GPT-2 release.
Among the 124,439,808 compared scalars, 123 share native bits. The
component distances range from 1.155% for norms to 4.504% for the
attention output projections. Comparison with CODI omits all three
appended rows because the two releases assign different roles to them.

**Qwen2 peers.** The comparison includes 151,665 identical token ID and
string pairs. Both releases allocate 151,936 token rows. Open-dCoder also
declares a mask token at ID 151665, which falls outside the common prefix.
Across the mapped coordinates, attention cosine is 0.921615, MLP
cosine is 0.183789, norm cosine is 0.996988, and embedding cosine is
0.052786. The result describes the released arrays in their architectural
coordinate layout. The source identifies a shared architecture and leaves
the exact initialization relationship unresolved.

**NCM.** Each generator depends on its own separately loaded VQ tokenizer.
Across Easy Sudoku, TinyStories, and XSum, the tokenizer and corresponding
generator had zero complete identical stored tensors, even when allowing
renamed keys. The generator keeps the frozen tokenizer outside its serialized
module tree. TinyStories and XSum also bind codebook heads through
nonpersistent buffers. Easy Sudoku uses untied heads.

| Artifact | Contents |
| --- | --- |
| [result.json](result.json) | Input identities, alias audit, coordinate coverage, component distances, and NCM stage dependency |
| [literal-pairs.jsonl](literal-pairs.jsonl) | Every unordered release pair and its counts by exact native locator, signature, bytes, and tentative parameter role |
| [content-classes.jsonl](content-classes.jsonl) | Cross-release equivalence classes by shape, native dtype, and logical SHA-256, including renamed occurrences |
| [numeric-coordinates.jsonl](numeric-coordinates.jsonl) | One row per audited coordinate, with native key names, compared shape, exact counts, and binary64 reduction terms |
| [independent-check.json](independent-check.json) | Rust check of all exact joins and replay against a second numerical reduction |

Literal-pair counts are `[entries, elements]`. Accounting stores one such
vector for each side. For equal locator, shape, and dtype, class counts
use a shared denominator and show the exact-byte subset. Excluded duplicate
aliases must have identical digest, shape, and dtype. Mere content
repetition never causes omission. Nonconstant parameter candidates have a
weight-like name and lack a known auxiliary role. Their classification
does not reveal optimizer state or whether training updated them.

Numerical rows use source-backed counterparts and common token rows.
The reported cosine and relative norm come from reductions over all included
elements of a component. A zero norm carries a null cosine or ratio, as
appropriate. Native byte counts and BF16-rounded-reference counts are
separate. The coordinate file retains individual weights' aggregate reduction
terms and contains no weight values. CODI effective update metrics apply only
to 48 projection matrices and use the published training recipe's alpha and
rank. The separately stored latent projection has its own coverage count.

## Query

```bash
jq '.numeric_pairs[] | select(.left == "gpt2" and .right == "codi-gpt2")' result.json
jq -c 'select(any(.members[]; .checkpoint == "opendcoder"))' content-classes.jsonl
jq -c 'select(.left == "gpt2" and .right == "codi-gpt2" and .adapter)' numeric-coordinates.jsonl
```

## Reproduce

Run from the Violet checkout with access to its validated
`module-survey-01/observations` directory, the immutable public model cache,
the existing module survey Python environment with NumPy, Torch and
Safetensors, and Rust 1.100.0. Use a fresh output path. Run each command
inside the shared bounded CPU worker.

```bash
python -B experiments/capability-atlas/backbones/test_compare.py
python -B experiments/capability-atlas/backbones/compare.py \
  --root "$public_root" --survey "$survey_observations" \
  --out "$backbone_output/primary" --revision "$analyzer_git_sha"
python -B experiments/capability-atlas/backbones/compare.py --independent \
  --root "$public_root" --survey "$survey_observations" \
  --out "$backbone_output/replay" --revision "$analyzer_git_sha"
cargo +1.100.0 run --offline --locked --release \
  --manifest-path experiments/capability-atlas/backbones/check/Cargo.toml -- \
  "$survey_observations" "$backbone_output/primary" "$backbone_output/replay"
```

The second run uses Torch reductions and checks every adapter update against
the low-rank Gram norm identity and an independently oriented multiplication.
The Rust checker reads the inventory manifests directly and reproduces
the exact joins and content memberships before reconciling the replay.

The replay passed on all 231 file pairs, five complete cross-release content
classes, and 734 audited coordinates. The bounded worker recorded about
2.39 GB peak memory on the primary scan. Floating-point cosines can round a
few binary64 units past their mathematical bounds. The Torch replay emitted
an interoperability deprecation warning during its finite-value checks and
completed successfully.
