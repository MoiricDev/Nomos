#!/usr/bin/env bash
set -euo pipefail

source_manifest=${1:?source manifest required}
anchors=${2:?anchor roster required}
world=${3:?Violet World binary required}
media=experiments/X-30/media
journal=experiments/X-30/state/journal.py
trim=experiments/X-31/publisher/trim-projection.py
artifacts=${VIOLET_X30_ARTIFACTS:?lifecycle evidence directory required}
scratch=${VIOLET_X30_SCRATCH:?lifecycle scratch directory required}

cp -- "$source_manifest" "$artifacts/source.json"
cp -- "$anchors" "$artifacts/anchors.json"
sha256sum "$world" "$journal" "$trim" "$media/"{media,inference,native,reason}.py > "$artifacts/tools.sha256"
python3 -B "$trim" stage "$source_manifest" "$scratch/derived"
cp -- "$scratch/derived/manifest.json" "$artifacts/projection.json"
python3 -B "$media/inference.py" observe "$scratch/derived" "$artifacts/native" --anchors "$artifacts/anchors.json"
python3 -B "$media/reason.py" integrate "$artifacts/native/observations.json" "$artifacts/world" \
  --journal "$journal" --world "$world" --db "$artifacts/world.sqlite"
python3 -B "$journal" export "$artifacts/world.sqlite" "$world" > "$artifacts/world-events.jsonl"
