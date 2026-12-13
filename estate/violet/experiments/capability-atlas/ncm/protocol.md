# NCM weight and scale intervention protocol

This protocol was frozen before any campaign predictions. It measures whether particular stored weights causally affect native outputs and where the effects enter the latent hierarchy. The three released bundles share the same coarse-to-fine idea but differ in their initial code source, head construction, and task decoder.

## Fixed panel and settings

- XSum uses eight consecutive official XSum test parquet rows, zero-based indices 16–23, excluding the previous survey's indices 0–15. Only articles enter the candidate sandbox. Grade against the corresponding public references with the existing stemmed ROUGE scorer, including its lead control. ROUGE measures overlap with the reference and cannot establish factual support. Keep the adapter's first-512-IDs input boundary.
- TinyStories uses eight independent unconditional seeds 101–108, excluding the previous seed 42. Retain the same published level-zero unigram draw and generator PRNG seed within each pair. Report output drift, first changed token, and output length. The reference for drift is the seed-matched unedited run. There is no canonical story for a seed and no narrative quality judgment.
- Sudoku Easy uses published test puzzle rows 16–23, excluding the previous survey's indices 0–15. Grade shape, clues, Sudoku constraints, and match to the corresponding published answers using the existing grader.
- Release revision `d342ce8aaea58830eef3b8ad473664673e41f692`, upstream implementation revision `c70274273f489abc73832b2b98584a8483b6b203`, public inputs without answer keys, CPU FP32, four Torch threads, width eight for XSum and Sudoku and width one for TinyStories. Use otherwise unmodified native adapter and checkpoint settings.

## Fixed interventions and controls

| Arm | Intervention | Expected stage boundary |
| --- | --- | --- |
| `native` | Released weights and settings | Capture codes, raw decoder IDs and rendered output |
| `first-head` | Perturb the first learned per-scale generator projection (`lm_heads.0.proj.weight` for both text bundles, `lm_heads.0.weight` for Sudoku) | First learned scale is 0 in XSum and Sudoku, and 1 in TinyStories. The TinyStories level-zero draw remains equal under matched seeds |
| `last-head` | Perturb the last learned per-scale generator projection (`lm_heads.8.proj.weight`, `lm_heads.10.proj.weight`, `lm_heads.11.weight` respectively) | All earlier sampled scales are exactly unchanged |
| `decoder` | Perturb tokenizer `decoder.middle_block.mlp.c_proj.weight`, replaying each native code vector at native width | The complete sampled code trace is fixed; differences originate in token decoding |
| `restored-decoder` | Replay the same codes after restoring the decoder tensor | Native raw IDs and rendered outputs must reproduce exactly |
| `first-scale`, `mid-scale`, `penultimate-scale` | Keep native code contributions through level 0, through zero-based level `floor(n_levels/2)`, or through level `n_levels-2` respectively. Decode their cumulative native residual at the full native width using unedited decoder and settings | This probes dependence on the omitted residuals, with the retained codes and output shape fixed |

Perturbations add `0.25 * ||W||₂ / ||roll(W) - W||₂ * (roll(W) - W)`, using the flattened Frobenius norm and a cyclic shift by one in the matrix input-column dimension. The same rule applies to each tensor, including differences in size across checkpoint families. Preserve every bias and every other tensor. Hash the live target before, during, and after each intervention and require exact restoration, with achieved delta and changed-entry count. The original artifacts are mounted read-only. Use exact readback and identical sampler settings to protect against implementation and RNG confounds. Abort result production on an earlier-than-allowed scale change, a failed restoration or decoder replay mismatch.

Record per-case scale widths, raw IDs, text/cells, raw positional drift and changed-prefix length, paired grades where available, and all zero outcomes. Prefer smaller versus larger effect comparisons within a bundle, where equal-norm head shifts change the same number of learned parameters. The resulting effects apply to these finite perturbations and panels. A difference in positional code drift identifies a causal path without locating semantic features. Restore checks use the original tensors and the code-matched decoder replay. The fixed-width residual truncation is an intervention on the decoder input distribution.

The primary XSum endpoint is per-article ROUGE-L F1. A mean difference of at least 3 points in either direction is the operational threshold. Report paired wins, ties and losses. The primary TinyStories endpoint is the fraction of raw decoder positions changed against the matched seed. Require at least 25% drift in four or more seeds for substantial mechanical drift. The primary Sudoku endpoint is valid solves preserving the given clues, with an absolute paired change of two or more solves as the operational threshold. These are descriptive thresholds. The source item or seed is the paired unit.
