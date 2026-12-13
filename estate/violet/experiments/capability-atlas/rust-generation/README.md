# Complete Rust function generation

The [protocol](protocol.md) and [cohort manifest](cohort.json) freeze eight MultiPL-E HumanEval Rust tasks, their published function stubs and the original assertions. Both released models receive the same public source. Qwen uses its instruct chat format and Open-dCoder continues the source with its released diffusion decoder. Both emit a single bounded completion on each task.

## Native outcomes

| Model and framing | Compiled | Passed the published tests |
| --- | ---: | ---: |
| Qwen Coder, registered body-only parser | 0/8 | 0/8 |
| Open-dCoder, registered body-only parser | 0/8 | 0/8 |
| Qwen Coder, supplemental complete-definition replay | 2/8 | 2/8 |

Qwen emitted fenced full-function text on all eight inputs. The registered grader inserted that text into the open stub, and all eight reconstructed programs failed compilation. The post hoc replay removed only Markdown framing and used the emitted Rust source as a complete definition. `sum_product` and `string_xor` compiled and passed unchanged published assertions. The other six completions failed compilation, including all four that reached the 128-token cap. The replay source was committed before scoring these complete definitions. It uses the same frozen stream, cases and native endpoint.

Open-dCoder emitted Rust body continuations, the eligible format for the registered grader. All eight had compiler errors. The native 16-step decoder returned 128 tail tokens with two residual mask tokens per case, which the release's special-token decoding skips. The complete-definition sensitivity applies to outputs that supply their own function definition.

Qwen used 70.34 worker seconds and peaked at 2.53 GB. Open-dCoder used 131.67 worker seconds and peaked at 3.40 GB. The model-specific prompt and decoding procedures differ. This diagnostic concerns eight public stubs with one sampled output each and possible training exposure. The [result](result.json) retains per-case dispositions, source identities, checksums and local receipts. [Atlas claims](claims.json)

## Replay

Use a fresh private archive with unique worker receipts under `/data/violet/public-models/`. Run each step through `workflow/run-cpu` while holding `/data/violet/public-models/module-survey-01/cpu.lock`. The stage starts from the exact official Parquet bytes and an isolated interpreter with DuckDB. The models receive only the public projection through the offline sandbox. The grader checks every frozen input hash before reading native completions and has access to the private assertion projection separately.

1. Run `stage.py DATASET OUTPUT` and check its new `cohort.json` against the repository manifest.
2. Run `infer.py` once for each native emitter, saving predictions below `ARCHIVE/qwen-coder-instruct` and `ARCHIVE/opendcoder`. The terminal worker receipts preserve the exact arguments and environment readback.
3. Run `grade.py --archive ARCHIVE --output OUTPUT` after both predictions are frozen. The native grader compiles the reconstructed Rust with the original assertion tail and runs the binary in a separate offline sandbox. A trusted wrapper records that the published assertion function returned.
4. Run `replay_definition.py ARCHIVE OUTPUT` on the same frozen Qwen stream to reproduce the supplemental whole-source framing.
