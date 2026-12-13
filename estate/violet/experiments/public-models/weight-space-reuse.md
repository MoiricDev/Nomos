# Reusing pretrained representations in Violet

Start with a small public checkpoint and an independently checked task.
Restrict the intervention to the smallest set of weights that could
change the desired outcome. The model supplies proposals through a
typed interface. The deterministic evaluator retains admission and
commit authority.
[Weight and capability atlas](../capability-atlas/README.md)

## Donor selection

These are native weight file sizes at audited publisher revisions.
Peak execution memory and model-file size measure different things.
The local baseline is an instruction-tuned coding model. The three
other Apache-2.0 checkpoints and the Liquid custom-license checkpoint
are distinct future comparisons.

| Donor | Native weights | Violet disposition |
| --- | ---: | --- |
| Qwen2.5-Coder-0.5B-Instruct, `ea3f2471` | 0.99 GB | Cached BF16 donor and first CPU experiment |
| Qwen3.5-0.8B-Base, `dc7cdfe2` | 1.75 GB | Base-model replication candidate with a qualified loader |
| LFM2.5-350M-Base, `9960764e` | 0.71 GB | Smallest audited native donor. LFM Open License v1.0 |
| Gemma 4 E2B, `433813a6` | 10.25 GB | Multimodal option. Weights alone exceed the GPU cap |
| Inkling 2 Mini, `b85c3cfa` | 19.53 GB main shard | Full native checkpoint exceeds the 16 GB worker limit. Its 3.4B active parameters describe compute per token |

[Cached donor protocol](rust-tune/protocol.md) ·
[Qwen3.5 release](https://huggingface.co/Qwen/Qwen3.5-0.8B-Base/tree/dc7cdfe2ee4154fa7e30f5b51ca41bfa40174e68) ·
[Liquid release](https://huggingface.co/LiquidAI/LFM2.5-350M-Base/tree/9960764e30892e01f29a6dc23df2533fcd8bd5ae) ·
[Gemma release](https://huggingface.co/google/gemma-4-E2B/tree/433813a669639fd7eaa83155828e9000ed357d53) ·
[Inkling release](https://huggingface.co/thinkingmachines/Inkling-2-Mini/tree/b85c3cfa615fc413cc9af3379f491b963f3b586a)

## What changes with each intervention

| Intervention | Property to verify |
| --- | --- |
| Function-preserving transformation | A matched change to every affected operator preserves input/output behavior under the transform's assumptions. Net2Net supplies examples |
| Frozen donor with a new readout | Task-relevant information is recoverable under a small supervised head and beats reset and lexical controls |
| Direct edit of existing tensor values | Both targeted behavior and held functional outcomes survive matched sham, collateral and restoration checks |
| Block transplant | A transplant first reproduces the donor's block in its original coordinates. A separate test checks representation compatibility in the recipient |
| Distillation | The student learns useful teacher behavior under a measured supervision and compute budget |

X-24 verified a surgical Qwen edit's logit effects. Baseline, target
and sham all passed 31 of 37 Rust cases. X-25 used a 895-value column
edit. All three variants passed 22 of 30 fresh Exercism cases. The
target fixed Dominoes and broke Minesweeper. These results establish
fine-grained control over particular scores and conflicting effects on
executable behavior. [Operator audit](rust-tune/result-01.json) ·
[Column intervention](wsp-rust/protocol.md)

## First hypothesis and acceptance

A frozen donor's final-context vector (h) may carry usable information
about a room instruction's goal and temporal order. Use the rank-four
readout (z=BAh+b). Fit only (A,B,b) to training labels, and emit a
typed formula from the training-only deck. The donor uses its original
tokenizer and weights. The executive core continues to run the task's
independent equivalence check. A learned readout establishes a separate
capability from a function-preserving weight transformation.

The adapter emits three matched proposal arms with the same loss,
parameter count, training examples and optimizer budget. One extracts
the pretrained features, one preserves the embeddings and reinitializes
all contextual blocks, and one uses hashed unigram/bigram features.
Freeze the readout position and training configuration. Before a
promotion run, reserve a source panel disjoint from prior evaluations
and group delexicalized paraphrases across the split. Include a
truth-reversing word-order diagnostic. Grade every command by
independent temporal equivalence to its reference, including
out-of-deck references as misses. Record the coverage ceiling, paired
wins and losses, wrong admissions, elapsed time and peak memory.
Include native retrieval and original-donor constrained choice. Fix
the material utility threshold before revealing scores.

The development smoke used 39 training examples and 13 additional
development inputs. Each fitted head occupies 14,888 bytes. The
four-core repeat took 16.23 seconds and peaked at 2.82 GB, with
byte-identical heads and proposals. A custody census found 355
instructions in 286 exact room-name-masked groups after removing
groups that touch any of the 72 earlier graded examples. This is
a ceiling for split construction before grouping near-paraphrases.
[Development smoke receipt](weight-space-reuse-smoke.json)

Choose the simplest proposer that meets the utility threshold. If the
lexical arm ties, the study has no demonstrated need for contextual
weights. If reset weights match the donor, the study has no demonstrated
contribution from pretrained contextual weights. A positive result
supports reuse of task-relevant features for this task. General
temporal reasoning, a JEPA predictor, and a new solver each require
separate training objectives and their own independent checks.
[Controlled probes](https://aclanthology.org/D19-1275/) ·
[Net2Net](https://arxiv.org/abs/1511.05641) ·
[Model stitching](https://arxiv.org/abs/2106.07682) ·
[Distillation](https://arxiv.org/abs/1503.02531) ·
[Room-history evidence](../reasoning-expedition/constraint-grounding/temporal/cleanup-compiled-result.md)

The held readout trial matched 11 of 24 rules with pretrained
context, 16 with reset contextual layers and pretrained embeddings,
12 with lexical features, and 17 with native retrieval. Violet
retained native retrieval for this comparison and kept the adapter
available for research. [Held-source result](../reasoning-expedition/constraint-grounding/temporal/frozen-rule-head-result.md)
