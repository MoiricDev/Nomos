#!/usr/bin/env bash
set -euo pipefail

launcher=${1:?absolute lifecycle path required}
root=${2:?X-31 archive root required}
world=${3:?Violet World binary required}
context="$root/attempts/x31-publisher-context-build-01/evidence/context"
verification="$root/verification"
observation_plan=${4:-"$root/publisher/observation-attempts.json"}
case_runner=experiments/X-31/publisher/candidate.py

wait_for_attempt() {
  local attempt=$1
  while [[ ! -f "$attempt/terminal.json" ]]; do
    sleep 10
  done
  python3 -B -c 'import json,sys; sys.exit(json.load(open(sys.argv[1]))["command_exit"] != 0)' \
    "$attempt/terminal.json"
}

wait_for_attempt "$root/attempts/x31-publisher-context-build-01"
for cohort in publisher creator; do
  if [[ $cohort == publisher ]]; then
    films=(noaa nasa mit)
    prefix=''
  else
    films=(kurzgesagt 3blue1brown veritasium)
    prefix='creator-'
  fi
  for film in "${films[@]}"; do
    observe_id=$(python3 -B -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' \
      "$observation_plan" "$film")
    observe="$root/attempts/$observe_id"
    candidate="x31-$cohort-$film-cases-01"
    if ! wait_for_attempt "$observe"; then
      printf 'Observation terminal failure: %s\n' "$observe" >&2
      continue
    fi
    if [[ $film == nasa ]] && ! python3 -B -c 'import json,sys; sys.exit(any(w["status"] != "ready" for w in json.load(open(sys.argv[1]))["windows"]))' \
      "$observe/evidence/projection.json"; then
      printf 'NASA recovery did not restore all projected windows: %s\n' "$observe" >&2
      continue
    fi
    if [[ -e "$root/attempts/$candidate" ]]; then
      printf 'Existing candidate attempt retained: %s\n' "$candidate"
      continue
    fi
    python3 -B "$launcher" "$root" "$candidate" 1800 -- bash -euc '
      python3 -B "$@" "$VIOLET_X30_ARTIFACTS/comparison"
    ' _ "$case_runner" "$cohort" "$film" "$observe" "$verification/${prefix}roster.jsonl" \
      "$verification/${prefix}control-roster.jsonl" "$context" "$world" \
      || printf 'Candidate terminal failure: %s\n' "$candidate" >&2
  done
done
