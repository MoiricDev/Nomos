# Standalone language models and deterministic controls

The language model comparison measures likelihood of public news text. The flow
experiment checks a sampler against a known distribution. The memory and
admission cases check deterministic behavior with synthetic inputs. Each exposes
its own native measurement through the shared JSONL envelopes
`{"id": "...", "case": {...}}` and `{"id": "...", "prediction": {...}}`.

## Mamba-130M and GPT-2 on XSum

The public fixture starts with the first 16 test rows in the [pinned XSum
Parquet](https://huggingface.co/datasets/EdinburghNLP/xsum/resolve/7d4d486c2f8ef850b1a11aead99b894ff3dd7da9/data/test-00000-of-00001.parquet)
(SHA-256 `224e9dbc6fed987759c1954603b43cb280b8d475d78893779130aa707d967ed7`).
Use the nine articles that have at least 2,048 UTF-8 bytes for all three tiers.
Each arm tokenizes the same prefix with its released tokenizer, provides its
native beginning-of-text token, and teacher-forces all prefix tokens. Count
only the text targets and divide total negative log likelihood by the total
UTF-8 bytes and `ln(2)`. The byte boundaries are UTF-8 valid on every selected
article. [XSum paper](https://arxiv.org/abs/1808.08745)

| Prefix bytes per article | Total bytes per arm | GPT-2 bits/byte | Mamba bits/byte | GPT-2 median forward | Mamba median forward |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 128 | 1,152 | 1.342559 | 1.344848 | 43.95 ms | 173.82 ms |
| 512 | 4,608 | 1.105086 | 1.093591 | 99.87 ms | 476.61 ms |
| 2,048 | 18,432 | 0.944288 | 0.936535 | 439.70 ms | 2,081.52 ms |

Both arms used batch size 1, six intra-op threads, one inter-op thread, no
cache, a common 1,024-position limit, Transformers 4.51.3 and PyTorch
2.8.0+cpu in FP32 on the Intel Core i7-10750H. Mamba ran the Transformers
sequential selective scan. GPT-2 ran eager attention. Median forward times
exclude tokenization, model I/O, and reduction of logits to loss. The full
worker peaked at 1,306,542,080 host bytes for GPT-2 and 1,470,603,264 for
Mamba. One run per arm provides a descriptive latency comparison for these
implementations and prefix lengths. The checkpoints differ in tokenizer and
pretraining. Possible pretraining overlap with the news articles is unknown.
[Mamba checkpoint](https://huggingface.co/state-spaces/mamba-130m-hf/tree/1e76775f628fbf1350fbe4dbb3d971ba64af25a1) ·
[Mamba paper](https://arxiv.org/abs/2312.00752) ·
[GPT-2 checkpoint](https://huggingface.co/openai-community/gpt2/tree/607a30d783dfa663caf39e06633721c8d4cfcd7e) ·
[GPT-2 release](https://github.com/openai/gpt-2)

The input kind is `article` with a text field. The prediction kind is
`text_likelihood_profile`. Each of its three measurements includes nominal
byte cap, actual bytes, scored tokens, sum of NLL in nats, and forward nanoseconds.

`run.py` accepts `--batch-size {1,2,3,4}` for the text arms and defaults to 1.
It groups consecutive articles within the same byte tier and splits the group
when padding would add more than 25% to its real token positions. Each call is
limited to 1,024 positions per sequence and 4,096 padded positions in total.
Right padding follows the real causal prefix, and scoring uses only real tokens.
Predictions retain article order and ascending byte tiers.

`forward_ns` measures the wall time of the model call containing the
measurement. Rows in a shared call report the same duration. For throughput,
sum each call once using `identity.json`'s `forward_calls`. The call records
identify the byte tier, zero-based first case index, row count, padded width,
and measured wall and process CPU nanoseconds. The interval covers the forward
call, with model load, tokenization, warmup and loss reduction outside it.

## Discrete flow matching

The Rust candidate starts with two masks and applies the paper's independent
coordinate Euler step with the posterior denoiser velocity. A known joint law
supplies the oracle posterior for every mask pattern. The candidate propagates
probability mass through all nine states and runs 32,768 seeded draws for each
case. The panel uses correlated, anticorrelated and independent target laws at
1, 2, 4, 16 and 64 steps. [Discrete Flow Matching, equations 12 and 24](https://arxiv.org/html/2407.15595#S2.SS4)

Under the linear scheduler, each coordinate reveals at an independent uniformly
distributed step. A tied reveal draws both bits from their unconditional
marginals. A sequential reveal draws the second bit conditioned on the first.
The endpoint is the target joint law mixed with the product of its marginals
at weight `1 / steps`. The grader checks the enumerated endpoint and the sampled
histogram against this separately derived law. The product of marginals is a
one-step control. Exact total variation from the target drops from 0.350 to
0.005469 for the correlated law and from 0.413 to 0.006453 for the anticorrelated
law at 64 steps. The independent law stays exact to floating-point precision.
A two-draw autoregressive oracle can recover the exact joint directly. This
qualification uses oracle conditionals and two bits. X-05 still
requires a learned posterior and a matched executable-edit comparison. The
masked predictor in X-04 trailed grammar on its separate native repair task.
[Cases](dfm-cases.jsonl) · [Prior editing evidence](../../model-comparisons/README.md)

Input kind `masked_dfm` provides the target mass on `00, 01, 10, 11`, step count,
draw count and seed. Prediction kind `dfm_endpoint` reports the four exact Euler
endpoint masses and four sample counts in that order.

The instrumentation records the pre-step and post-step masses in the order
`00, 01, 0M, 10, 11, 1M, M0, M1, MM`, where `M` is a mask. It also records both
coordinate kernels at `MM`, with categories `0, 1, M`. The endpoint masses and
sample counts must equal the original frozen output before the grader accepts
the trace. Across 261 checked steps, total variation error against the analytic
state masses and kernels was below `2.75e-16`. Every empirical terminal
histogram was within 0.007161 total variation of its exact finite-step law.

## Prior standalone results and control qualifications

| Mechanism | Native input and outcome | Evidence scope |
| --- | --- | --- |
| Typed retrieval, BM25 | Answer a knowledge graph question with a supporting witness. In the stricter X-14 validation, typed returned 10/10 correct conclusions and 8/10 with exact witnesses using 21 records. BM25 returned 6/10 and 4/10 using 80 records. | The independent validation grades answer and witness jointly. Two correct typed abstentions lacked an exact witness. The synthetic qualification reached 24/24 per arm. [Strict results](../../X-14/runs/validation-v2-report-schema-2/score.json) · [Independent verification](../../X-14/validation/sealed/verification.md) |
| Harness²-style guidance | Fixed or adapted guidance receives a released retrieval context and returns a supported conclusion. The two exploratory X-14 cases scored 2/2 per arm at unequal token costs. | This two-case comparison reached ceiling. Larger matched-cost guidance gains remain open. [Pilot outcomes](../../X-14/qualification/exploratory/runs/guidance-v1/score.json) · [Original Harness² work](https://arxiv.org/abs/2610.14224v1) |
| Typed grammar and classical exact baselines | Grammar enumerates edits to a bounded typed expression, then ranks them from public examples. It returned 22/32 correct first repairs with public ranking and 28/32 with a learned selector. Both covered 30/32 in the first eight candidates. The native evaluator tried all 81 input pairs. | X-23 used previously seen development cases. A separate 123-case, five-seed X-04 comparison favored grammar over the masked editor by 12.43 points in functional correctness and 13.34 points within 1 ms. [X-23 repair pipeline](../../composite/runs/development-20261119/README.md) · [X-04 score](../../model-comparisons/README.md) |
| Exact search and table dynamics | BFS matched 256/256 whole reachability queries on X-15 development data. X-03's lookup-table planner led the action-conditioned latent planner by 13.05 points across five seeds on 697 held-out cases. | Reachability used an executable exact reference. Planning used the same frozen action semantics and search budget. The two studies have distinct tasks. [Reachability replay](../../campaign-verification/x15-development-score-replay.md) · [Planning comparison](../../model-comparisons/README.md) |
| Licensed edit retrieval | A 1,320-pattern Rust edit index proposed first choices correct on 17/32, covering 18/32 in its first eight candidates. | X-23 used the same development cases and 81-input native oracle as grammar. Qualification for repository-scale patch generation remains open. [Standalone arms](../../composite/runs/development-20261119/result.json) |
| Open-dCoder-0.5B | With the same X-23 four public examples and typed edit mask, the standalone eight-candidate pool scored 14/32 first and 17/32 covered with the public ranker. Unary learned ranking scored 16/32 first within the same coverage. | Historical offline model evidence on reused development cases. Fresh confirmation stayed sealed. [Release](https://huggingface.co/fredzzp/open-dcoder-0.5B/tree/d0d86d5b99960c05258bb1f8265dd91564dbac67) · [Per-arm evidence](../../composite/runs/development-20261119/result.json) |
| Qwen2.5-Coder-0.5B-Instruct | Choose between two Rust operators given the surrounding program. The baseline passed 31/37 HumanEvalPack native tests and 22/30 Exercism native tests, where the majority operator per pair also passed 22/30. Unrestricted first-token exact match was 7/30 on the Exercism panel. | Historical offline checkpoint evidence. Each native test scores a single supplied gap, and hosted public code may overlap pretraining. X-24 and X-25 retained the original checkpoint after the edited and sham comparisons. [Released base](https://huggingface.co/Qwen/Qwen2.5-Coder-0.5B-Instruct/tree/ea3f2471cf1b1f0db85067f1ef93848e38e88c25) · [X-24 native receipt](../../public-models/rust-tune/result-01.json) · [X-25 native receipt](../../public-models/wsp-rust/result-01.json) |
| Memory replay and deterministic rollback | Replay a chosen journal prefix into a key-value state. A matching duplicate is idempotent. A conflicting reused event ID leaves state unchanged. Selecting the earlier revision reconstructs the earlier state byte for byte. | X-26 checks rollback in a bounded in-memory projection. A separate X-08 learner comparison tested frozen and FIFO controls, reduced forgetting with random replay, and reproduced 60 model and buffer states after restoring an older checkpoint. It missed its retention gate. Durable crash recovery for a learner is a separate question. [Cases](control-cases.jsonl) · [Learned replay result](../../X-08/continual-replay/result.md) · [ER-JEPA episodic replay](https://arxiv.org/abs/2609.36952) |
| Scoped verification | A finite verifier proved a closure property over 216 reservoir transitions, replayed a refutation, tested six of 54 rotor groups, and marked an unobserved capacity unknown. The independent verifier rejected four changes to the report. | X-09 verified the reported scopes. The proof covers the enumerated finite transitions. [Report](../../X-09/runs/scoped-verdicts-v1/report.json) · [Verification](../../X-09/runs/scoped-verdicts-v1/verification.log) |
| Telemetry completeness | At 486 accepted claims per method across 1,134 synthetic cases, revision-aware indexed and scoped controls both made zero false claims. An arrival-order comparator made 222. | The more selective scoped method tied the strongest indexed control at matched coverage. The replay covers the declared omission and reorder schedules. [X-10 comparison](../../X-10/README.md) |
| Typed admission | A simulated grant binds a principal, resource, revision and allowed operations. The request returns a typed admission or rejection. An unscoped control checks only the principal and a recognized operation. | This X-26 qualification tests authority predicate semantics on synthetic requests without executing effects. X-12 still requires an independently frozen coding-workload acceptance test. [Cases](control-cases.jsonl) |
| Guarded reconciliation | A controller uses fresh complete observations and durable operation IDs in a reservoir simulator. Across 72 episodes per arm, guarded issued 0 indeterminate requests and had 0 decreasing applies versus 130 and 35 for basic. Both converged on all 60 feasible cases. Guarded recovered 12/12 lost acknowledgments with no extra writes. | X-11 independently replayed 144 episodes and 1,872 ticks. The scope covers six fixed fault schedules and assumes accurate revisions and eventual complete observations in feasible cases. [X-11 receipts](../../X-11/README.md) |

The memory input kind `memory_replay` supplies an ordered event journal and the
requested prefix length. The prediction kind `memory_state` returns the
reconstructed state or an unknown revision. The admission kind
`typed_admission` supplies a simulated grant and a raw request. Its prediction
kind `admission_decision` contains the decision, deterministic reason and
unscoped control decision.

The memory candidate reconstructed the expected result on all seven cases. Both
admission rules accepted the two valid requests. Typed admission blocked all
11 invalid requests. The unscoped rule admitted eight.

## Replay and retained evidence

The native candidate revisions are `9e6c6aec6e78fca0a217714775c953d214f067d3`
for text and `3116e221d4ac40a845a093f28136ef83c797bb1b` for finite controls.
The instrumented flow run uses `9cfabd38776c0312aac4dd4e88d402eca475868f`.
The grader uses `bbffb85896d08203e60a3a4279f355bfd8605574`. The archive lives under
`/data/violet/public-models/module-survey-01/other`. Each run directory contains
the mounted input stream, the frozen prediction stream, and an identity record.
Sibling worker receipts record host memory, configuration and elapsed time.
XSum source text and model weights stay outside the repository.

[Candidate runner](run.py) · [Pinned Rust build](controls/Cargo.lock) ·
[Independent formulas and deterministic scoring](grade.py) · [Scores](result.json) ·
[Runtime map](runtime.json)
