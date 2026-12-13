# ARC-AGI-2 checkpoint and puzzle identity

Both ARC-AGI-2 checkpoints contain a learned puzzle-indexed table inside the
released state dictionary. A bounded 16,384-byte read of each checkpoint
exposes the ZIP's first pickle entry. The [metadata reader](arc-release-metadata.py)
inspects only pickle opcodes in the archive metadata.
The release listings separately identify the full checkpoint digests.
[ARC release records](arc-releases.json)

| ARC-AGI-2 release | Checkpoint bytes | Puzzle table shape | Stored table values |
| --- | ---: | --- | ---: |
| Sapient HRM, `checkpoint` with ZIP entry `step_181776/data.pkl` | 2,250,983,821 | 1,045,829 × 512 | 535,464,448 |
| ARC Prize TRM public verification, `step_723914` | 2,467,988,810 | 1,191,730 × 512 | 610,165,760 |

The table is named `_orig_mod.model.inner.puzzle_emb.weights` in both
containers. These counts describe stored learned state. A small recurrent
trunk can still depend on a large task-specific lookup. The separate TRM
ARC-AGI-1 release is a different fit and occupies its own package.
[Sapient release](https://huggingface.co/sapientinc/HRM-checkpoint-ARC-2/tree/ee2c595e8b9dd061a448f6f65fca997bd2227c74) · [ARC Prize releases and training recipe](https://huggingface.co/arcprize/trm_arc_prize_verification)

The packages provide checkpoint configuration and weights. TRM also includes
its verification implementations of the core and loss head. Each upstream
dataset builder assigns integer rows to puzzle and augmentation names during
preprocessing and emits `identifiers.json`. The two package listings contain
no such mapping. HRM enumerates directories with `os.scandir` and files with
`glob` before calling the seeded shuffle. The original enumeration order is
needed to derive the exact learned row for a named puzzle. The advertised
seed, raw ARC-AGI-2 submodule revision and model tensor shape provide the data
and table dimensions but leave that order unspecified. TRM starts from the
published ordered challenge JSON and has an explicit rebuild recipe. Its
reconstructed mapping would still need to be checked against the
checkpoint's row assignments before a paired run. [HRM preprocessor](https://github.com/sapientinc/HRM/blob/ac15626f8db096a63c775b84c9dc868776a6feda/dataset/build_arc_dataset.py) · [TRM preprocessor](https://github.com/SamsungSAILMontreal/TinyRecursiveModels/blob/c01103738605ba39d1430519b1ee0c62f4c707f8/dataset/build_arc_dataset.py) · [ARC Prize HRM analysis](https://arcprize.org/blog/hrm-analysis)

The paired developer diagnostic is pending a release-bound HRM map or an
independently validated reconstruction. Its feasible scope is eight
prespecified public ARC-AGI-2 test grids, a canonical orientation, the
correct checkpoint-specific row and the blank-identifier control, and an
equal limit of 16 outer calls. Keep the transformed grid representation,
candidate count and exact output scorer fixed. This would compare within-fit
task-ID dependence and describe the two checkpoint behaviors on the same
cases. The full public verification performs many augmentations and votes,
and has a different inference cost. The strongest existing direct identity
ablation concerns the separate ARC-AGI-1 TRM fit. [TRM identity ablation](https://arxiv.org/html/2512.11847v1#S5)
