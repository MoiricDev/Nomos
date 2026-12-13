# X-26 concurrent GPT-2 and Mamba forwards

Both public checkpoints stay resident in separate processes inside one offline
sandbox. Each gets one logical CPU per physical core across three disjoint cores
on the same Fedora worker. The worker enforces the 16 GB cgroup memory ceiling
with zero swap. Each process loads a pinned FP32 checkpoint and tokenizer, warms
up once, then runs its teacher-forced next-token forward twice. A coordinator
waits for both processes before releasing each measured forward. The cache is
disabled and the two tokenizers must round-trip the same frozen UTF-8 XSum prefix.

The first measured forward has no hooks. The second records each called
PyTorch module, its call count and its direct parameter names. The trace joins
those names to literal checkpoint keys when the runtime and stored names agree.
The replay resolves GPT-2’s base-model prefix and tied head against its stored
header. Its 12 legacy attention bias buffers are recorded separately from its
148 learned keys. Mamba has 242 learned keys, including the embedding shared
with its language-model head.
For the first invocation at each module path it records input and output shapes,
dtypes, full-tensor finiteness, float32 L2 norms and SHA-256 digests of at most
64 equally spaced flat elements in logical tensor order. These hooks expose
PyTorch module boundaries. Functional operations inside a module can be
identified from the pinned model source, independently of which intermediates
the module exposes.

Parity compares the complete logits tensors and their native byte digests
within each process. Interval intersections use the host's monotonic clock after
both checkpoints are loaded. The measured intervals end before whole-logit hashing
and loss calculation. Hook work contributes to the instrumented wall time.
Each child RSS is its lifetime process high-water mark. The worker receipt's
`memory_peak_bytes` covers the cgroup for the full attempt, which also
includes launcher work and file-backed memory charged to the group.

## Observed cohort

The worker receipt for `pair-01` binds the run to
`38d271168a6841212caeadc0c30c4faca28a0ba1` and the first frozen XSum preview
row `38264402`. Both processes ingested the same UTF-8 prefix. The local
tokenizers produced 512 GPT-2 tokens and 517 Mamba tokens.

| Checkpoint | Warm forward | Instrumented forward | Process peak RSS | Called module paths | Calls |
| --- | ---: | ---: | ---: | ---: | ---: |
| GPT-2 | 1.166 s | 2.409 s | 1,271,652,352 B | 163 | 163 |
| Mamba-130M | 3.934 s | 5.410 s | 1,268,314,112 B | 221 | 245 |

The intervals intersected for 1.166 s without hooks and 2.409 s with hooks.
The cgroup peaked at 2,024,177,664 bytes over the 16.243 s worker attempt.
No memory limit or OOM event was recorded. Both models reproduced every
logit bit for bit when instrumented.

GPT-2’s first attention layer exposed a combined query/key/value projection
with shape `[1,512,2304]` and post-softmax attention weights with shape
`[1,12,512,512]`. Mamba’s first mixer exposed activations at its gated
projection `[1,517,3072]`, causal convolution `[1,1536,520]` and
state-space parameter projection `[1,517,80]`. The pinned Mamba source
uses the CPU sequential recurrence in the mixer, and its runtime hook
records the mixer result at shape `[1,517,768]`. The conv1d hook runs
before the native slice that trims the padded convolution to 517 positions.

The trace and terminal summary live under
`observations/runtime/pair-01/` in the local campaign archive. The worker
receipt is `observations/runtime/pair-01.worker.json`. Its Fabric run ID is
`8a3ff910-bd5d-5672-a027-938896fb74f8`.

## Replay

Use a checkout of the worker's pinned revision and an unused result directory
under the local archive. The commands below assume the original campaign's
staged checkpoint and runtime paths.

```bash
archive=/data/violet/public-models/module-survey-01
run=pair-replay-01
flock "$archive/cpu.lock" workflow/run-cpu \
  --receipt "$archive/observations/runtime/$run.worker.json" -- \
  /usr/bin/python3 -B experiments/intelligence-modules/observations/runtime/run_pair.py \
  --fixture "$archive/public/xsum-16-prefix512.jsonl" \
  --gpt2 /data/violet/public-models/baselines/gpt2/607a30d783dfa663caf39e06633721c8d4cfcd7e \
  --mamba "$archive/other/mamba-1e76775f" \
  --venv /data/violet/composite-v1/proposals/upstream/venv \
  --output "$archive/observations/runtime/$run"
```

Verify the trace, worker limits and checkpoint links against the local archive
from a checkout that includes `verify_pair.py`.

```bash
python3 -B experiments/intelligence-modules/observations/runtime/verify_pair.py \
  --cohort "$archive/observations/runtime/$run" \
  --worker "$archive/observations/runtime/$run.worker.json" \
  --gpt2 /data/violet/public-models/baselines/gpt2/607a30d783dfa663caf39e06633721c8d4cfcd7e \
  --mamba "$archive/other/mamba-1e76775f" \
  --output "$archive/observations/runtime/$run/terminal.json"
```
