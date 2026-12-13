# Public pretrained models

Violet starts from published weights for its local learned modules. The [catalog](catalog.json) pins the weight repositories, implementation revisions, selected files, upstream content digests and available license information. [Import and edit checks](runs/import-20261119.json) record local feasibility. File sizes below use decimal MB and include the selected configuration and tokenizer files.

| Track | Local bundle ID and size | Suitable first comparison |
| --- | --- | --- |
| Next-concept modeling | `ncm-xsum` 654 MB, `ncm-tinystories` 578 MB and `ncm-sudoku-easy` 162 MB | Measure reconstruction or generation on the appropriate language or board data. Each bundle includes the learned tokenizer and coarse-to-fine generator. [Authors’ models](https://github.com/HazyResearch/ncm) |
| Joint-embedding prediction | `lewm-pusht` 72 MB | Predict the consequences of actions on the published PushT manipulation task. Compare with repeating the last observation. [LeWM weights](https://huggingface.co/quentinll/lewm-pusht) |
| Energy-based reasoning | `cram` 2.2 MB and `ebr` 85 MB | Measure whether a learned energy ranks a valid solution above a nearby invalid one. Include an exact constraint checker. Each bundle contains maze, Sudoku and graph-coloring weights. The maze releases use different tasks. [CRAM](https://github.com/Prefrontal-AI/CRAM) · [EBR](https://github.com/wwillchen/ebr) |
| Recursive reasoning | `trm` 49 MB and `hrm-maze` 109 MB | Vary refinement steps on a fixed task and measure correctness and cost. TRM includes a Sudoku fit and a six-type pencil-puzzle fit from the GAR study. HRM uses Maze-Hard. [TRM checkpoints](https://huggingface.co/MaximeILL/GAR_ckpts) · [HRM](https://github.com/sapientinc/HRM) |
| Discrete diffusion | `opendcoder` 1,276 MB | Produce Rust repair proposals at a fixed decoding and verification budget. The imported revision matches Violet’s previous run. [Existing adapter](../composite/proposals/README.md) |
| Continuous latent reasoning | `coconut-prontoqa` 807 MB and `codi-gpt2` 406 MB | Test hidden reasoning steps on their native logic and math tasks. The Coconut fit comes from the follow-up interpretability study. [Coconut fit](https://huggingface.co/connordilgren/gpt2-prontoqa-multimode-coconut) · [CODI fit](https://huggingface.co/zen-E/CODI-gpt2) |
| Supporting controls | `gpt2` 551 MB and `qwen-coder-instruct` 1,000 MB | GPT-2 supplies the local base and tokenizer for latent-model experiments. Qwen supplies a local left-to-right coding control alongside the separately hosted Luna Low. [GPT-2](https://huggingface.co/openai-community/gpt2) · [Qwen Coder](https://huggingface.co/Qwen/Qwen2.5-Coder-0.5B-Instruct) |

NCM, LeWM, Coconut, CODI and GPT-2 declare MIT. CRAM, Open-dCoder and the Qwen coding control declare Apache-2.0. The EBR, TRM and HRM weight repositories do not declare a separate weight license in their Hub metadata. Their linked code licenses are recorded separately in the catalog. Public download alone does not establish redistribution rights.

The [standalone module survey](../intelligence-modules/README.md) also measures the Mamba-130M state-space checkpoint against GPT-2 on the same news articles. The survey records its separately staged weights and execution recipe.

## Use the staged models

The private registry lives at `/data/violet/public-models`. The published baselines are read-only and grouped by bundle ID and upstream revision. Each starter copy in `variants/<id>/research-01/` is independently writable. Its `violet-parent.json` records every parent file digest. The additional CRAM variant `weight-edit-01` contains one demonstration update. Raw weights stay outside source control.

Run from the project root. To create a fresh variant, choose an unused name.

```sh
tool=experiments/public-models
workflow/run-cpu -- python3 -B "$tool/registry.py" fork ncm-tinystories codec-study-01
workflow/run-cpu -- python3 -B "$tool/registry.py" verify ncm-tinystories
```

The import command can stage one ID, several, or the whole catalog when given no IDs. Verified files in an interrupted import are reused. Import checks the upstream LFS SHA-256 or Git blob identity before publishing the bundle. The local manifest records SHA-256 for every file. The sources command checks out the eight pinned Git implementations in `implementations/`. Open-dCoder carries its custom model code within its bundle. Mount only the needed model, inputs and reviewed code inside a scored candidate workspace. Some full upstream research checkouts also contain datasets or evaluation answers.

```sh
workflow/run-cpu -- python3 -B "$tool/registry.py" import
workflow/run-cpu -- python3 -B "$tool/stage_sources.py"
workflow/run-cpu -- python3 -B "$tool/registry.py" verify
```

## Qwen weight surgery

The [Rust operator experiment](rust-tune/protocol.md) tests whether a single BF16 change in Qwen’s final normalization layer moves its preference between two tokens by a predicted amount. Both the targeted and magnitude-matched control variants are complete local checkpoints under `variants/qwen-coder-instruct/`. The [signed intervention](rust-tune/intervention-01.json) records the exact coordinates and predictions. All three variants produced the same 31 passing completions on 37 held-out functions. The targeted edit moved the two operator scores by the predicted relative amount on every function. [Run evidence](rust-tune/result-01.json)

## Local smoke checks

The shared CPU interpreter uses the [frozen Torch and Transformers environment](../composite/proposals/python-resolved.txt). The two small sets of extra dependencies live under the registry's `runtime/`. The NCM example accepts `--weights /path/to/variant` and uses the released TinyStories sampling settings, one seed and one CPU sample. The CRAM example takes one SGD step on the first maze in the upstream training split, writes a separate variant, loads it back and checks the original loss and digest. It requires an unused variant name and output filename.

```sh
registry=/data/violet/public-models
py=/data/violet/composite-v1/proposals/upstream/venv/bin/python
tool=experiments/public-models
workflow/run-cpu -- "$py" -B "$tool/check_weights.py"
workflow/run-cpu -- env PYTHONPATH="$registry/runtime/ncm-extras" HF_HUB_OFFLINE=1 \
    "$py" -B "$tool/ncm_sample.py" --seed 42
workflow/run-cpu -- env PYTHONPATH="$registry/runtime/cram-extras" \
    "$py" -B "$tool/cram_step.py" weight-edit-02 --output "$registry/receipts/cram-step-02.json"
```

To recreate the extras, install `hydra-core==1.3.2 omegaconf==2.3.0 antlr4-python3-runtime==4.9.3 PyYAML==6.0.3 packaging==25.0` into `ncm-extras` and `einops==0.8.1` into `cram-extras` with `uv pip install --python "$py" --target DIRECTORY`. Stage the two [pinned public training arrays](https://huggingface.co/datasets/locuslab/EqR-data/tree/bcb7d45c157c06a054b715933557d266f5bd9d7f/maze-30x30-unique-1k/train) as `data/maze-unique-bcb7d45c/train/all__inputs.npy` and `all__labels.npy` under the registry. The authors’ reader verifies both hashes before the update. Each other model's pinned implementation provides its native evaluation procedure. Resource admission and held-out benchmark comparisons remain separate from artifact import.

The follow-up programmed one final MLP column to test whether a context-sensitive signal could improve a Rust operator choice. The edit fixed Dominoes and broke Minesweeper. The parent, directed edit and control each passed 22 of 30 independent Exercism exercises. [Study and checkpoints](wsp-rust/README.md)
