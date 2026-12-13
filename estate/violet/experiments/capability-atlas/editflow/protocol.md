# Text8 edit flow checkpoint qualification

This supplements X-27 with Marten Lienen's independently released Text8 Edit
Flow. Keep these observations outside X-27's frozen model panel and primary
comparisons. The test asks whether the released checkpoint can rank concrete
variable-length edits toward authentic held-out Text8, and whether changing
the order of two learned rate outputs changes that behavior.

## Release and inputs

Use the [MIT-licensed upstream implementation](https://github.com/martenlienen/edit-flows/tree/8ca7a94f3b978d160fc21db7d676df9d7763a87b)
and [MIT-labeled checkpoint release](https://huggingface.co/martenlienen/edit-flows/tree/52495c170d6107825bc6e2a8d29e113006d47789).
The checkpoint is 2,887,183,269 bytes with SHA-256
`be50975bf28ac929f43df15d288faa61a899a199c3bbe528fbbc5142192fabb2`.
Load on CPU with PyTorch 2.13.0, `weights_only=True`, no extra pickle
globals, checkpoint EMA parameters, and the included SentencePiece tokenizer.
Use strict state loading into the released 12-layer, 1,024-hidden,
16-head backbone. Execute FP32 with six intra-op and one inter-op thread.

Use the author's [Text8 archive](https://mattmahoney.net/dc/text8.zip) and
[released split rule](https://github.com/martenlienen/edit-flows/blob/8ca7a94f3b978d160fc21db7d676df9d7763a87b/editflows/data/text8.py).
Split the original 100,000,000 bytes into 4,192-byte chunks. Test begins at
chunk `s = floor(0.95 * n)` for `n` chunks. For case `j = 0..17`,
take chunk `s + floor(j * (n-s) / 18)`, encode with the checkpoint tokenizer,
and use 127 tokens from offset 64, preceded by BOS. Corrupt index
`16 + ((37*j + 11) mod 96)`. Cycle restoring operations across insertion,
substitution and deletion by deleting the target token, replacing it, or
inserting extra noise before it, respectively. Draw noise with
`random.Random(20261119)` uniformly over ordinary token IDs, excluding the
target token and its neighbors for both noise operations. Ordinary IDs are the
tokenizer pieces outside BOS, EOS, PAD and UNK. No exclusions after seeing
predictions. Keep held-out clean token sequences outside the candidate mount.

## Evaluation and controls

Rank legal single edits at time `t=0.95`, without being told the repair type
or position. The model's score is its log rate for an operation at a token,
plus the log-softmax probability of the inserted or substituted symbol where
applicable. Use the released convention of insertion after the addressed
token. Protect BOS and exclude special tokens from proposals. Exclude
substitution of a token with itself. Rank the full eligible pool jointly and
freeze five actions per case; ties use operation order insertion,
substitution, deletion, then position and token ID.

Use the same action pool and output budget for a bidirectional bigram-delta
control. Fit add-one-smoothed transition probabilities over the same tokenizer
on the first 240 Text8 chunks, one BOS and an end marker per chunk. Score the
local change in log likelihood for each action, then normalize within each
operation so that the three operations have equal prior mass. Include the
unchanged input as an analytical no-op control. After predictions freeze,
independently apply each action to the corrupted token sequence and report
restoration top-1 and top-5 and predicted operation-type top-1 with paired
case-level outcomes. Count equivalent edits that reconstruct the same clean
sequence. Report effects against the controls descriptively over these 18
cases. This synthetic corruption probe measures edit ranking on held-out
Text8, and uses one late time, known one-edit count and a small panel.

For the causal check, swap output rows 0 and 2 of
`lambda_head.2.weight` and the corresponding biases; row 1 and the symbol
heads stay fixed. Predict that native insertion and deletion log-rate tensors
swap while the substitution log rates and both symbol heads stay equal
(within absolute tolerance 1e-5). Rerank under the altered parameters,
record exact tensor and output digests, restore both tensors from clones, and
require restored native rates and symbol logits to equal the original bit for
bit on all cases. No direction of end-to-end change is required for the
mechanistic claim. Archive per-case action ranks, candidate pool sizes, and
timing.

Also run the release's `EditFlow.sample_flow_euler` on one length-100
uniform-noise sample, seed 55, 100 Euler steps. Archive token trajectory,
native attempted action counts by operation, and decoded endpoint. This
records execution of learned variable-length sampling separately from scored
edit recovery.
