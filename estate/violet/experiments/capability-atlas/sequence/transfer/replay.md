# Replay the WikiText-2 transfer

Use the [transfer protocol](protocol.md) and [input manifest](inputs.json).
Prepare an empty archive and download the protocol's pinned parquet into it
as `wikitext-2-raw-test.parquet`. Use candidate commit
`5fd1b72202c0568b546758dbae3c2a39ea83adb0` as Git HEAD for both model runs.
Use PyArrow 26.0.1 to project the article prefixes.

```sh
set -eu
archive=/path/to/new/transfer/archive
lock=/data/violet/public-models/module-survey-01/cpu.lock
arrow_python=/path/to/python-with-pyarrow
candidate=5fd1b72202c0568b546758dbae3c2a39ea83adb0
venv=/data/violet/composite-v1/proposals/upstream/venv
gpt=/data/violet/public-models/baselines/gpt2/607a30d783dfa663caf39e06633721c8d4cfcd7e
mamba=/data/violet/public-models/module-survey-01/other/mamba-1e76775f
study=experiments/capability-atlas/sequence/transfer

flock "$lock" workflow/run-cpu --receipt "$archive/project.worker.json" -- \
  "$arrow_python" -B "$study/run.py" --archive "$archive" project \
  d0f5d95c2cbd986925d774c9d312d9f8e56c3349
cmp "$archive/inputs.json" "$study/inputs.json"

measure() {
    model=$1
    checkpoint=$2
    flock "$lock" workflow/run-cpu --receipt "$archive/$model.worker.json" -- \
      /usr/bin/timeout --kill-after=1s 55s /usr/bin/python3 -B \
      "$study/run.py" --archive "$archive" score "$candidate" "$model" \
      --checkpoint "$checkpoint" --venv "$venv"
}
measure gpt2 "$gpt"
measure mamba-130m "$mamba"
```

Run the verifier with the tracked XSum result in a checkout containing both
study results. The main result anchors the checkpoint revisions and the
exact hashes of all four tested matrix states.

```sh
flock "$lock" workflow/run-cpu --receipt "$archive/verify.worker.json" -- \
  rustup run 1.100.0 cargo run --offline --locked \
  --manifest-path "$study/verify/Cargo.toml" --target-dir "$archive/verify-target" -- \
  "$archive" "$study/inputs.json" "$study/../result.json" > "$archive/result.json"
```
