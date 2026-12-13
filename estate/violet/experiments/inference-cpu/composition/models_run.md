# Run the native Rust operator proposer and critic

The [protocol](../../composite/operator-critic/protocol.md) fixes all 37 public
X-24 HumanEvalPack Rust operator cases, both released model snapshots,
truncation, and the agreement policy. The answer-free input contains the source
flanks and two legal operators. Each sandbox receives this input on stdin and
mounts only the selected checkpoint, adapter and dependencies.

Open-dCoder tokenizes both possible completed sources, checks that they differ
at one token, and masks it. The replacement token includes the existing space
before the operator. Its bidirectional forward sees both flanks. The adapter
projects the released head onto the two permitted token IDs, using the preceding
position as in the native diffusion shift. On the first case, a separate check
compares the projected logits with the full head and changes the suffix under
bidirectional and causal masks. Diagnostic forwards stay outside the primary
Open-dCoder forward timings.

Open-dCoder freezes before the live proposer runs. Qwen uses the original X-24
adapter, and its choices must match the archived output byte for byte. Equal
proposals route to `agree` with one operator. Unequal proposals route to
`test_both` with the two operators in proposer–critic order and a null selected
operator. No tests run in either candidate sandbox. The typed case and reply
views are projections of these same records for the generic module interface.

Run from a clean checkout of the candidate revision with a fresh output path.

```sh
set -eu
archive=/data/violet/public-models
panel="$archive/rust-tune-01"
output="$archive/inference-cpu-01/composition-models"
flock "$archive/module-survey-01/cpu.lock" workflow/run-cpu --receipt "$output.worker.json" -- \
  /usr/bin/timeout --kill-after=1s 239s /usr/bin/python3 -B \
  experiments/inference-cpu/composition/models_run.py \
  --records "$panel/fixtures/heldout.jsonl" \
  --qwen-reference "$panel/heldout-baseline/predictions.jsonl" \
  --qwen-checkpoint "$archive/baselines/qwen-coder-instruct/ea3f2471cf1b1f0db85067f1ef93848e38e88c25" \
  --dcoder-checkpoint "$archive/baselines/opendcoder/d0d86d5b99960c05258bb1f8265dd91564dbac67" \
  --venv /data/violet/composite-v1/proposals/upstream/venv \
  --output "$output"
```

`identity.json` marks a complete candidate run. It binds the 37 responses and
all typed views to the immutable native outputs and identifies disagreements.
Archive `solver.jsonl`, `qwen/`, `dcoder.jsonl`, and `identity.json` with the
worker receipt before independent scoring.

## Call either module from a coordinator

`models_adapter.py` consumes a typed `rust_operator_case` JSONL shard and emits
`predictions.jsonl` under the fresh destination with one typed
`rust_operator_prediction` per ID. It also writes native logits and an identity
binding the staged model, the incoming shard, and the predictions. Supply
between one and 64 distinct cases per call. A shard that cannot map an
Open-dCoder operator pair to one native token fails with the implicated ID.

```sh
/usr/bin/python3 -B experiments/inference-cpu/composition/models_adapter.py \
  qwen-coder-instruct typed-cases.jsonl native-qwen
/usr/bin/python3 -B experiments/inference-cpu/composition/models_adapter.py \
  opendcoder-rust-operator typed-cases.jsonl native-dcoder
```

Run these commands inside the shared bounded CPU worker. `--archive` and
`--venv` override the staged model root and Python environment. Each command
loads only the requested model. The historical replay and independent grader
handle the archived reference and tests.
