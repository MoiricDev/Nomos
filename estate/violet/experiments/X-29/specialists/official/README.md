# Official WMT14 and LM1B

The [protocol](protocol.md) uses the authors' pinned [inference and evaluation
source](https://github.com/HazyResearch/ncm/tree/c70274273f489abc73832b2b98584a8483b6b203).
The [driver](drive.py) verifies released artifact hashes before launch. It
executes CPU adaptations of the authors' shard and merge code, with the scoring
worker receiving the separate translation references or the language-model
grader. The model tokenizer and VQ-VAE are distinct artifacts.

Stage these filenames under `$VIOLET_X29_SPECIALISTS_ARCHIVE/official/input`.
The registry and checkpoint revisions are also recorded by the driver.

| Local filename | Pinned source |
| --- | --- |
| `wmt14-generator.pt`, `wmt14-tokenizer.pt`, `wmt14-config.yaml` | `wmt14/{generator.pt,tokenizer.pt,config.yaml}` in the [NCM checkpoint release](https://huggingface.co/hazyresearch/ncm-checkpoints/tree/d342ce8aaea58830eef3b8ad473664673e41f692/wmt14) |
| `wmt14-sources.pickle`, `wmt14-references.pickle` | The [public WMT14 data release](https://huggingface.co/datasets/hazyresearch/ncm-datasets/tree/6580ba41a4b0a976dde876fbe84d25327617b0e6/wmt14) files `sources.pickle` and `reference_translations.pickle` |
| `lm1b-generator.pt`, `lm1b-config.yaml`, `lm1b-tokenizer.pt` | `lm1b/{small/generator.pt,small/config.yaml,tokenizer.pt}` in the [NCM checkpoint release](https://huggingface.co/hazyresearch/ncm-checkpoints/tree/d342ce8aaea58830eef3b8ad473664673e41f692/lm1b) |
| `lm1b-medium-config.yaml`, `lm1b-large-config.yaml` | Exact `config.yaml` from the corresponding release directory, with generators staged on admission |
| `qwen-tokenizer/` | Config, tokenizer, tokenizer config, vocabulary and merges from [Qwen3 0.6B](https://huggingface.co/Qwen/Qwen3-0.6B/tree/c1899de289a04d12100db370d81485cdf75e47ca) |
| `bert-tokenizer/` | Config, tokenizer, tokenizer config and vocabulary from [BERT base uncased](https://huggingface.co/google-bert/bert-base-uncased/tree/86b5e0934494bd15c9632b12f734a8a67f723594) |
| `gpt2-large/` | Safetensors, config, tokenizer, vocabulary and merges from [GPT-2 Large](https://huggingface.co/openai-community/gpt2-large/tree/32b71b12589c2f8d625668d2335a01cac3249519) |
| `score-packages/` | SacreBLEU 2.5.1 and its dependencies, installed in a separate Python 3.12 target directory |

Run from a source checkout containing this lane. `stage` writes distinct
candidate inputs and references before either arm runs.

```sh
runner=experiments/X-29/specialists/official/run
"$runner" stage
"$runner" infer wmt14 release
"$runner" infer wmt14 guided
"$runner" score wmt14 release
"$runner" score wmt14 guided

"$runner" infer lm1b release
"$runner" infer lm1b no-penalties
"$runner" score lm1b release
"$runner" score lm1b no-penalties
experiments/X-29/specialists/official/run-scale
```

The per-arm reports retain hashes for sources, tokenizers, frozen inputs and
predictions. Each original protocol digest resolves to the worker’s source revision. They also record checkpoint sizes, parameters and official scores.
The [scale runner](run-scale) stages Medium and Large after the Small scores
pass and the observed Small memory leaves headroom. The [module evidence](../model-evidence.json) includes these identities and scores with task scope.
