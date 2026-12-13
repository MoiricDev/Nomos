# Native latent module survey

The adapters execute released checkpoints on their own task formats. Every native screen uses 16 cases selected by source order before inference. Only the public JSONL projection is delivered to a model process. The runtime is CPU-only, in Violet's bounded worker and a network-disabled Bubblewrap namespace. Checkpoint tensors and independent references stay on local disk.

| Model | Released weights | Implementation and data |
| --- | --- | --- |
| Coconut multimode | [PrOntoQA GPT-2 checkpoint 37](https://huggingface.co/connordilgren/gpt2-prontoqa-multimode-coconut/tree/4ec759a9f9b8a8e7e1a8d1e3e2d43eef969ac83f) | [Pinned follow-up source and test split](https://github.com/connordilgren/are-lrms-easily-interpretable/tree/3c0c004e2cec09bdb26861c4fe5e39d2b0278cfe). The projection takes the first 16 questions. |
| CODI | [GPT-2 checkpoint](https://huggingface.co/zen-E/CODI-gpt2/tree/fd641b3d3edc59e4f534b55588e906588c9e36bb) | [Pinned CODI and GPT-2 test launcher](https://github.com/zhenyi4/CODI/tree/2c2314662c63e9f482ebc46614ffe9af17a241e5). The projection takes the first 16 GSM8K [main test rows](https://huggingface.co/datasets/openai/gsm8k/tree/740312add88f781978c0658806c59bc2815b9866/main). |
| LeWM | [PushT checkpoint and architecture](https://huggingface.co/quentinll/lewm-pusht/tree/22b330c28c27ead4bfd1888615af1340e3fe9052) | [Pinned LeWM source](https://github.com/lucas-maes/le-wm/tree/8edfeb336732b5f3ce7b8b210d0ba370a09e2cac) and the [published Lance conversion](https://huggingface.co/datasets/librakevin/lewm-pusht/tree/f15d59fd877b9556445a1209b2bc08891547380c) of the [expert trajectories](https://huggingface.co/datasets/quentinll/lewm-pusht/tree/655cd446b9929369d7d406001da85c15d1457850). The projection takes one step-0 clip from each of the first 16 episodes. |
| GPT-2 control | [Base model and tokenizer](https://huggingface.co/openai-community/gpt2/tree/607a30d783dfa663caf39e06633721c8d4cfcd7e) | The prompted base model supplies an additional reference point on both text projections. |

Every JSONL request has an `id` and a `case` object. Text cases are `prontoqa_boolean` and `gsm8k_numeric`. Each contains a `question` string. The response has the same `id` and a `prediction` with its own `kind`. The text kinds are `boolean_answer` or `numeric_answer`, each with an `answer` field. A null answer means the generation could not be parsed. The `pusht_next_embedding` case contains three 224×224 RGB JPEGs in base64 in `history` and a 3×10 normalized action array in `actions`. Its `latent_embedding` prediction contains 192 finite coordinates in `embedding`, defined by the ViT CLS readout and learned projector at LeWM revision `22b330c28c27ead4bfd1888615af1340e3fe9052`.

- **Coconut** uses the authors' native greedy generator with six hidden-state substitutions and a 32-token answer cap. The direct mode uses the same release's trained direct-answer interface. The zero-feedback control keeps the latent positions and replaces each substituted vector with zeros. The GPT-2 base control ranks the two answer tokens after `Answer:`. Score exact Boolean agreement.
- **CODI** uses the upstream model module and six projected latent feedback steps, with the GPT-2 evaluation launcher's BF16 arithmetic, token boundaries, greedy sampling and 256-token cap. Cases run singly on CPU. The zero-feedback control replaces each projected vector with zeros. The GPT-2 base control decodes greedily with a 32-token cap after `The answer is:`. Parse the last number in the continuation, as in the upstream CODI evaluation.
- **LeWM** observes steps 0, 5 and 10 and predicts the embedding of step 15. Each consecutive block of five 2-D actions is normalized with statistics from the full Lance table before flattening. Controls repeat the last observed embedding and rotate the three action blocks within the same trajectory. Score mean squared error against the separately encoded future frame. The use of expert train trajectories and lossy JPEG frames restricts this to a native behavior check on data from the training distribution.

`project_text.py` and `project_pusht.py` generate distinct candidate and grader streams. `run_offline.py` mounts the selected checkpoint, the minimal upstream modules and the local runtime. Text continuations and stage traces go to diagnostics. Predictions on standard output contain only the typed response. The PushT reference encoder receives only the target image stream in a separate run.

```sh
r=/data/violet/public-models/module-survey-01
p="$r/latents"
s=experiments/intelligence-modules/latents
flock "$r/cpu.lock" workflow/run-cpu --receipt "$p/runs/example.worker.json" -- \
  python3 -B "$s/run_offline.py" prontoqa_boolean native --max-new-tokens 32 --trace \
  < "$p/public/prontoqa.jsonl" > "$p/runs/example.predictions.jsonl" 2> "$p/runs/example.stderr"
python3 -B "$s/score.py" boolean_answer "$p/public/prontoqa.jsonl" \
  "$p/scoring/prontoqa.jsonl" "$p/runs/example"
```

The runner uses the shared pinned CPython 3.12.16, Torch 2.8.0 CPU and Transformers 4.51.3 environment. The CODI extra packages are PEFT 0.15.2, Accelerate 1.7.0 and psutil 7.0.0. PushT inference uses Pillow 12.2.0 and the registry's einops 0.8.1. Its source projection uses pylance 14.0.3 and PyArrow 20.0.0.

## Results

| Task | Native | Controls |
| --- | --- | --- |
| PrOntoQA exact match | Coconut latent 16/16 | Same fit in direct mode 16/16, same fit with zero feedback 16/16, GPT-2 token-choice 10/16, constant true 10/16 |
| GSM8K exact match | CODI 7/16 | CODI with zero feedback 3/16, GPT-2 greedy 1/16, last number in the question 1/16 |
| PushT mean squared encoder-space error | LeWM 0.002695 | Repeating the last observed embedding 0.116874, rotating the action blocks 0.018208 |

All text arms emitted a parseable answer for every case. The Coconut results do not establish that latent feedback is necessary on these examples. CODI with ordinary feedback solved four additional examples, while all three examples solved in the zero-feedback arm remained correct.

LeWM beat both controls on every selected clip. The future embeddings of these clips cluster tightly. A post-hoc cyclic rotation assigns each episode the next episode's encoded target and returns mean MSE 0.000093606, with positive error in all cases. Pairwise target MSE ranges from 0 to 0.000377749. The leave-one-out target centroid has mean MSE 0.000048964 and requires the other 15 grader targets. Fourteen target JPEGs are distinct. The native prediction ranks the true target first in two cases when ties count, with mean reciprocal rank 0.2550 versus 0.2445 for random target labels under the same tie rule. Its own-target mean MSE is 0.002695 and its next-episode-target mean MSE is 0.002718. These are characteristics of the frozen sample, which supports an action-conditioning effect against the stated controls and gives little evidence about identification of the individual future trajectory.

[Aggregate results and receipt digests](results.json) include per-arm CPU timings and first-case runtime trace identities. `export_traces.py` exports tensor shape, dtype, finiteness and norm from the native runner's diagnostics. `diagnose_pusht.py` recomputes the post-hoc clustering measures from frozen predictions and grader targets.
