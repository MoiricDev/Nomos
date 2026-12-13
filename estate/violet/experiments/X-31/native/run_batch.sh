#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 6 ]]; then
  echo 'Usage: run_batch.sh ROSTER SOURCE_ROOT SPLIT START STOP WORLD_BINARY' >&2
  exit 2
fi

here=$(dirname "$0")
python3 -B "$here/project.py" "$1" "$2" "$3" "$4" "$5"
python3 -B "$here/evaluate.py" "$1" "$VIOLET_X30_ARTIFACTS/projection.json" "$6"
