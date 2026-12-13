# Released coding models and native Rust operator completion

This study asks whether Open-dCoder's right flank changes a native Rust outcome and whether the previously selected Qwen final-normalization scalar generalizes to a disjoint collection. It also measures how much of Open-dCoder's suffix effect survives removal of one named projection.

## Cohort

Use the local pinned Exercism Rust release at `0a9b22d667da5a226bf480b0152ae29dfba99545`. Exclude all exercise IDs admitted by either X-25 Exercism stage plus exact whitespace-normalized full-source matches to the 155 retained HumanEvalPack Rust references. These are public tasks with possible model-training exposure.

Traverse dependency-free practice exercises with one Rust test file and a published Rust example in ascending SHA-256 order of UTF-8 `violet-capability-atlas-coding-v1:` plus slug. Accept sites using the X-25 lexer, with a literal ASCII space on both sides and a nonempty left/right flank. For each exercise choose the minimum digest of the same salt, slug, colon and decimal character offset. Offer `["+", "-"]` or `["==", "!="]` in fixed order. Admit at most 30 exercises whose unchanged example passes the published tests under Rust 1.100.0, edition 2024. A failed canonical control is retained in the exclusion audit. No admission decision uses a noncanonical outcome or model output. Save the fixed ordered IDs and both public-question and grader digests in a separate JJ revision before model inference. Each model must admit exactly the same IDs and a valid representation for every site.

Run both complete reconstructed choices against the published tests after prediction freeze in the existing bubblewrap harness. An alternative compile failure or assertion failure is a native failure. Equivalent options remain in the denominator. An unknown evaluation status, changed canonical control, or missing case prevents valid scoring. Score the selected option's native status.

## Open-dCoder suffix and projection interventions

Load `fredzzp/open-dcoder-0.5B` at `d0d86d5b99960c05258bb1f8265dd91564dbac67`; the pinned `model.safetensors` SHA-256 starts with `59c1a005`. Use its released bidirectional denoiser with the existing Violet SDPA compatibility bridge and 256-token near-slot retention. Use the release's one-position right shift and restricted logits as validated against the full LM head. Evaluate one mask and restricted argmax per case and arm, with ties by choice order. FP32, six intra-op threads, one inter-op thread, inference mode, batch one, no cache.

For each case run the following frozen arms:

| Arm | Input | Intervention |
| --- | --- | --- |
| real | Original retained suffix | Native attention and weights |
| neutral | Replace retained suffix with repetitions of the tokenizer's single space token | Same sequence length, positions, prefix, gap and weights |
| seam-real | Original retained suffix | In all 24 blocks, mask attention from the prefix and gap queries to every right-flank key; leave all other visibilities unchanged |
| seam-neutral | Neutral suffix | Same seam mask |
| zero-real | Original retained suffix | Zero every element of `model.layers.23.self_attn.o_proj.weight` in memory |
| zero-neutral | Neutral suffix | Same projection intervention |
| restored | Original retained suffix | Restore exact projection values, then re-run native computation |

Measure the actual shape, nonzero count, orientation, norm and before/zero/restored tensor digests. Pins stay read-only and can be checked afterward. Verify neutralization preserves the left input and the position of every token. Verify seam real/neutral and native/restored maximum absolute differences across both logits at most `1e-4`, and restricted/full head agreement at `1e-4 + 1e-5 * abs(reference)`. Observe the 24 model attention calls under the actual mask on a fixed first-case audit. The seam isolates the effect of right-flank token content through these attention layers. Equal-length space replacement changes the token distribution and code plausibility. The projection edit removes all layer-23 attention output, so any changed suffix sensitivity under the edit may interact with other attention computations. Report raw claim thresholds and exceptions.

## Qwen checkpoint intervention

Use the pinned `Qwen2.5-Coder-0.5B-Instruct` release at `ea3f2471cf1b1f0db85067f1ef93848e38e88c25` (weights SHA-256 starts with `f9523886`) and its original X-24 native chat prompt and inference bridge. That autoregressive chat arm receives the suffix before predicting its answer token. Load three immutable checkpoints from disk on the same data: original, X-24 target with `model.norm.weight[718]` set to BF16 positive zero, and same-magnitude sham at index `752`, also set to BF16 positive zero. Both original stored values are `0x40e5` (7.15625). Verify every stored checkpoint byte against the verified original except two bytes for the corresponding BF16 element. Verify the exact coordinate and output token weights at reload, invariance of pre-normalization activations, and the signed analytic margin-shift equation of X-24 within its original tolerance of `1e-4 + 1e-5 * abs(predicted shift)`.

## Decision and artifacts

For Open-dCoder the primary comparison is real versus neutral. Report paired pass counts, wins, losses, exact one-sided paired sign-test p and repeat-control maxima. Read a positive native gain only for a positive difference with `p <= 0.05` and passing seam, restore and head controls. Report signed correct-minus-alternative margin shifts, restricted log loss and argmax changes. Report the same paired comparisons descriptively for the seam and projection arms. Compute the case-wise change in suffix effect after zeroing the projection; report the mean signed and absolute change. For Qwen require verified arithmetic and positive paired native accuracy gains over both parent and sham at `p <= 0.05` to claim transfer of the weight intervention. Report restricted loss and output changes for all registered comparisons. Cross-model baseline counts are descriptive because the native readouts and formatting differ.

Save only compact receipts and aggregate evidence in JJ. Keep candidate inputs, raw output, grader material and all terminal worker receipts under the local coding archive. Inference sandboxes receive only the public projection, exact runtime scripts and the pinned checkpoint. No native answers or test code are mounted to model execution.
