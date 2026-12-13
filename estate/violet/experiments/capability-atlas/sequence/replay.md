# Replay the XSum projection study

The [protocol](protocol.md) was frozen in Git commit
`cc5f74b9b46ce4cf068dc143c1cb96ff1c4f9b8c` before model measurements.
Use candidate commit `624e035f7dbda69472c95f6b5a5e5309f52b6283` for all
six model invocations. Make that commit the Git HEAD in a separate
Jujutsu workspace so its identity appears in the bounded worker receipts.

Prepare a new archive directory and download the official test Parquet at the
URL in the protocol as `xsum-test.parquet`. Use a local Python environment
with PyArrow 26.0.1 for source-only projection. Work from the repository root.
The shared lock serializes workers.

```sh
set -eu
archive=/path/to/new/sequence/archive
lock=/data/violet/public-models/module-survey-01/cpu.lock
arrow_python=/path/to/python-with-pyarrow
candidate=624e035f7dbda69472c95f6b5a5e5309f52b6283
venv=/data/violet/composite-v1/proposals/upstream/venv
gpt=/data/violet/public-models/baselines/gpt2/607a30d783dfa663caf39e06633721c8d4cfcd7e
mamba=/data/violet/public-models/module-survey-01/other/mamba-1e76775f
study=experiments/capability-atlas/sequence

flock "$lock" workflow/run-cpu --receipt "$archive/project.worker.json" -- \
  "$arrow_python" -B "$study/run.py" --archive "$archive" project \
  c051702a0cd78936592117d8dee2bfcaab378bf6
cmp "$archive/inputs.json" "$study/inputs.json"

measure() {
    model=$1
    checkpoint=$2
    shard=$3
    output=$4
    flock "$lock" workflow/run-cpu --receipt "$archive/$output.worker.json" -- \
      /usr/bin/timeout --kill-after=1s 55s /usr/bin/python3 -B \
      "$study/run.py" --archive "$archive" score "$candidate" "$model" "$shard" "$output" \
      --checkpoint "$checkpoint" --venv "$venv"
}
measure gpt2 "$gpt" 1 gpt2-1
measure mamba-130m "$mamba" 1 mamba-1
measure mamba-130m "$mamba" 2 mamba-2
measure gpt2 "$gpt" 2 gpt2-2
measure gpt2 "$gpt" 1 gpt2-replay
measure mamba-130m "$mamba" 1 mamba-replay
```

From a checkout containing the verifier, build and run it in a worker with the
frozen source-only manifest. This reads the model receipts and all numeric
predictions. It checks article coverage, same-byte denominators, shape and
norm matching, restoration and numerical replay before scoring either model.
Predictions, worker receipts and timing-dependent report digests will vary
with a new execution.

```sh
flock "$lock" workflow/run-cpu --receipt "$archive/verify.worker.json" -- \
  rustup run 1.100.0 cargo run --offline --locked \
  --manifest-path "$study/verify/Cargo.toml" --target-dir "$archive/verify-target" -- \
  "$archive" "$study/inputs.json" "$gpt" "$mamba" > "$archive/result.json"
```
