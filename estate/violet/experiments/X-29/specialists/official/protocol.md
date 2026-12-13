# Official NCM text releases

Evaluate the WMT14 German-to-English and LM1B Small weights from the authors'
checkpoint release. Bind the generator, VQ-VAE and tokenizer files and invoke
the pinned native shard and merge sources on CPU with offline local mounts.

WMT14 uses rows 8–15 of the authors' public test projection, in published order.
Require eight distinct source strings and withhold their English references
from both candidate arms. Compare the released default generation settings
with the authors' documented classifier-free guidance value 1.0. Both arms
use the same batch size and same case IDs. Record the actual 96-token prefix
width and original source token counts. The offline merge uses corpus BLEU,
lowercase BLEU, chrF and whitespace word-count ratio. Report these descriptive
scores for the eight public rows.

LM1B Small is an unconditional generator. Use one sample under each of its
five published evaluation seeds, retaining each full 128-token decoder
stream. Compare the released generation settings with a control that
disables both frequency and adjacency decoding penalties while holding
temperature, code sampling, level-zero prior and endpoint fixed. Score the
raw streams using the authors' FLM protocol and the pinned GPT-2 Large
release. Report generative perplexity and unigram entropy by seed and
their aggregate. The denominator is five generated strings, one per seed.
The full upstream generation setting uses 256 draws per seed.

The candidate consumes only its pinned config, checkpoint files, tokenizer
and WMT14 source-only slice. Only the separate grading worker receives the
reference projection or the GPT-2 Large weights. The worker lock serializes
all inference and grading. Preserve actual per-arm resource use and
terminal attempts. Use descriptive per-panel comparisons and retain all
outputs even when a control scores better.

The Medium and Large extension uses the same five LM1B seeds, BERT assets,
VQ-VAE weights, decoding arms and frozen GPT-2 Large score. Only the task's
published generator and associated config change. Run it after the Small
pilot establishes the CPU path. The Medium and Large inference subprocesses
have 280- and 420-second caps, with one cgroup per arm. Use measured Small
memory and the additional generator bytes to assess headroom before loading.
Keep any release that hits the cap as a separate resource outcome.
