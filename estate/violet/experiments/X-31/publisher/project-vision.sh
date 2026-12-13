#!/usr/bin/env bash
set -euo pipefail

source_id=${1:?source slot required}
source_manifest=${2:?source manifest required}
lane=experiments/X-31/publisher
artifacts=${VIOLET_X30_ARTIFACTS:?lifecycle evidence directory required}
cp -- "$source_manifest" "$artifacts/source.json"
sha256sum "$lane/trim-projection.py" "$lane/vision-handoff.py" experiments/X-30/media/media.py \
  > "$artifacts/tools.sha256"
python3 -B "$lane/trim-projection.py" stage "$source_manifest" "$artifacts/projection"
python3 -B "$lane/vision-handoff.py" prepare "$source_id" "$artifacts/projection" "$artifacts/vision-request.json"
