# Replay the text likelihood comparison

The [frozen protocol](protocol.md#gpt-2-and-mamba-likelihood) defines the four
XSum articles, three prefix tiers, arm order, resource budget and numerical
acceptance criterion. Candidate Git revision `8862f141373a3c8fda62c1d2204b4011acff9fa4`
contains the native adapter. Use its checkout for the model runs so the worker
receipt records that revision. Supply a fresh local directory for `archive`.

```sh
set -eu
survey=/data/violet/public-models/module-survey-01
venv=/data/violet/composite-v1/proposals/upstream/venv
revision=8862f141373a3c8fda62c1d2204b4011acff9fa4
archive=/data/violet/public-models/inference-cpu-01/text

run_panel() {
    model=$1
    checkpoint=$2
    shift 2
    i=0
    for batch in "$@"; do
        i=$((i + 1))
        result="$archive/text-$model-$i-b$batch"
        workflow/run-cpu --receipt "$result.worker.json" -- \
          /usr/bin/timeout --kill-after=1s 59s /usr/bin/python3 -B \
          experiments/intelligence-modules/other/run.py "$model" "$revision" \
          "$survey/public/xsum-16.jsonl" "$result" --checkpoint "$checkpoint" \
          --venv "$venv" --case-limit 4 --batch-size "$batch"
    done
}

run_panel gpt2 /data/violet/public-models/baselines/gpt2/607a30d783dfa663caf39e06633721c8d4cfcd7e 1 4 4 1
run_panel mamba-130m "$survey/other/mamba-1e76775f" 4 1 1 4
```

Use `text_replay.py "$archive" "$survey" "$revision"` with Python 3 to verify the
ordered IDs, independent UTF-8 byte boundaries, archived same-model singleton
scores, per-case token counts and NLL, unique measured calls, padded shapes and
bounds. It reports both pairs independently and records full-panel byte
throughput and scores, forward process CPU, sandbox elapsed including load,
whole worker peak, and hashes of each frozen prediction and receipt.
