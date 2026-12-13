# Latent capability atlas

The atlas exercises the released Coconut, CODI, and LeWM models at their runtime feedback and action-conditioning sites. The [frozen protocol](protocol.md), [CODI execution amendment](codi-execution.md), and [PushT simulator amendment](simulator-protocol.md) define the cohorts, controls, and scoring rules.

| Atlas ID | Published model and pinned revision | Runtime intervention site |
| --- | --- | --- |
| `coconut-prontoqa` | [Multimode Coconut GPT-2 checkpoint 37](https://huggingface.co/connordilgren/gpt2-prontoqa-multimode-coconut/tree/4ec759a9f9b8a8e7e1a8d1e3e2d43eef969ac83f) | Six FP32 768-feature GPT-2 final-layer hidden states substituted into the native `inputs_embeds` prefix. The producing stored parameters include `base_causallm.transformer.ln_f.weight` and `.bias`. |
| `codi-gpt2` | [CODI GPT-2 with LoRA and projector](https://huggingface.co/zen-E/CODI-gpt2/tree/fd641b3d3edc59e4f534b55588e906588c9e36bb) | Six BF16 768-feature vectors produced by learned `prj.1`, `prj.3`, `prj.ln` weights and biases, passed as `inputs_embeds` before updating the KV cache. |
| `lewm-pusht` | [LeWorldModel PushT checkpoint](https://huggingface.co/quentinll/lewm-pusht/tree/22b330c28c27ead4bfd1888615af1340e3fe9052) | FP32 normalized action inputs shaped `[B,3,10]` before `action_encoder.patch_embed`, `action_encoder.embed.0` and `.2`. Three observed 192-feature embeddings come from the ViT CLS and `projector`. The native causal `predictor` and `pred_proj` produce two 192-feature forecasts autoregressively. |

The intervention arms share the same SHA-256-pinned published checkpoints and alter runtime inputs only. The [survey inputs](../../intelligence-modules/latents/inputs.json) pin the native source and registered file fingerprints.

The [claims](claims.json) summarize scoped findings. The [results](results.json) record denominators, paired comparisons, checkpoint and input hashes, worker costs, and readbacks.

## Replay

Absolute paths and argument arrays are recorded in the worker receipts. The archive at `/data/violet/public-models/capability-atlas-01/latent` contains raw projections, outputs and logs. The isolated model processes receive only an explicit projection via standard input and read-only pinned dependencies. The Rust graders require Rust 1.100.0 and the checked-in lockfile.

- `stage.py` projects PrOntoQA records and GSM8K rows 128–175 from the published test splits and source episodes 16–39 from the public PushT expert-train corpus. It records source and projection hashes and the action normalization. `run.py` uses the survey's pinned offline namespace. Text candidate streams contain questions. PushT candidate forecasts use observed images and action plans. Separate target-only processes produce the embeddings used for grading.
- `simulator.py` qualifies deterministic cold starts in the pinned upstream physics. `stage_simulator.py` executes each action from identically restored histories and deduplicates the observed prefixes by exact state and pixel checks. Simulator target frames and physical states are projected separately from model inputs. `world_simulator.py` forecasts or encodes the prepared streams.
- `atlas-latent-grade` reads frozen primary projections and forecasts. An optional CODI count limits scoring to a completed contiguous prefix. `simulator-grade` scores the fixed action bank using both encoded targets and actual simulator terminal states.
