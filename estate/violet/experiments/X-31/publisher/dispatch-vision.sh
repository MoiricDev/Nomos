#!/usr/bin/env bash
set -euo pipefail
umask 077

root=${1:?X-31 archive root required}
world=${2:?Violet World binary required}
policy_sha=${3:?reviewed GPU policy SHA-256 required}
repo=$(pwd -P)
lane=experiments/X-31/publisher
launcher="$repo/experiments/X-30/lifecycle.py"
gpu="$repo/experiments/X-31/gpu"
policy="$gpu/film-policy.json"
python=$(readlink -f /usr/bin/python3)
plan_dir="$root/publisher/vision-plans"
read -r decision < "$root/publisher/observation-vision-mode"
[[ $decision == reviewed-gpu ]]
systemctl --user is-active --quiet violet-x31-gpu-pilot.service && exit 1
[[ $(sha256sum "$policy" | cut -d' ' -f1) == "$policy_sha" ]]
python3 -B - "$policy" "$root/gpu/comparison.json" <<'PYCODE'
import json
from pathlib import Path
import sys

policy, comparison = (json.loads(Path(path).read_bytes()) for path in sys.argv[1:])
method = {"split_vision": "split", "eager": "eager"}[policy["method"]]
selected = [row for row in comparison["cuda"] if (row["method"], row["batch"]) == (method, policy["batch_size"])]
if (len(selected) != 1 or selected[0]["delivered"] != 8 or not selected[0]["exact_equal"]
        or not selected[0]["qualified_speedup"] or selected[0]["measured_speedup"] <= 1):
    raise SystemExit("The reviewed film policy must match a fully qualified pilot configuration")
PYCODE
mkdir -p "$plan_dir"

passed() {
  python3 -B -c 'import json,sys; x=json.load(open(sys.argv[1])); sys.exit(x["status"] != "passed" or x["command_exit"] != 0)' "$1"
}

for item in 'publisher mit 600 3600' 'creator kurzgesagt 600 3000' 'creator 3blue1brown 600 3600' 'creator veritasium 1200 7200'; do
  read -r cohort slot stage_seconds observe_seconds <<< "$item"
  prefix="x31-$cohort-$slot"
  stage="$prefix-project-01"
  vision="$prefix-vision-01"
  observe="$prefix-observe-01"
  project_attempt="$root/attempts/$stage"
  vision_attempt="$root/attempts/$vision"
  plan="$plan_dir/$slot.json"
  if [[ -e "$root/attempts/$observe" ]]; then
    printf 'Existing final attempt retained: %s\n' "$observe"
    continue
  fi
  if [[ ! -e "$project_attempt" ]]; then
    python3 -B "$launcher" "$root" "$stage" "$stage_seconds" -- bash "$lane/project-vision.sh" \
      "$slot" "$root/sources/$slot/source.json" || true
  fi
  if [[ ! -f "$project_attempt/terminal.json" ]] || ! passed "$project_attempt/terminal.json"; then
    printf 'Projection failed or has no confirmed terminal result: %s\n' "$stage" >&2
    continue
  fi
  if [[ ! -e "$vision_attempt" && ! -e "$plan" ]]; then
    python3 -B "$launcher" --gpu-build-receipt "$gpu/film.json" "$root" "$vision" 1200 -- \
      "$python" -I -B "$gpu/film.py" "$slot" || true
  fi
  if [[ ! -f "$plan" ]]; then
    if ! python3 -B "$lane/vision-handoff.py" plan "$project_attempt" "$vision_attempt" "$policy" "$policy_sha" "$plan"; then
      printf 'Could not freeze the final observation phase: %s\n' "$observe" >&2
      continue
    fi
  fi
  plan_sha=$(sha256sum "$plan" | cut -d' ' -f1)
  python3 -B "$launcher" "$root" "$observe" "$observe_seconds" -- bash "$lane/observe-from-projection.sh" \
    "$project_attempt" "$vision_attempt" "$plan" "$plan_sha" "$policy" "$policy_sha" \
    "$root/publisher/$slot-anchors.json" "$world" || printf 'Final observation failed: %s\n' "$observe" >&2
done
