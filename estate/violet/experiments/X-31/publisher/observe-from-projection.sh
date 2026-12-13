#!/usr/bin/env bash
set -euo pipefail

project=${1:?sealed projection attempt required}
vision=${2:?GPU vision attempt path required}
plan=${3:?frozen phase plan required}
plan_sha=${4:?phase plan SHA-256 required}
policy=${5:?reviewed GPU policy path required}
policy_sha=${6:?reviewed GPU policy SHA-256 required}
anchors=${7:?anchor roster required}
world=${8:?Violet World binary required}
lane=experiments/X-31/publisher
media=experiments/X-30/media
journal=experiments/X-30/state/journal.py
artifacts=${VIOLET_X30_ARTIFACTS:?lifecycle evidence directory required}

backend=$(python3 -B - "$project" "$vision" "$plan" "$plan_sha" "$policy_sha" <<'PY'
from hashlib import sha256
import json
from pathlib import Path
import sys

project, vision, plan = map(Path, sys.argv[1:4])
expected_plan, expected_policy = sys.argv[4:]
raw = plan.read_bytes()
route = json.loads(raw)
checks = (
    sha256(raw).hexdigest() == expected_plan,
    route['policy_sha256'] == expected_policy,
    (route['project_attempt'], route['gpu_attempt']) == (project.name, vision.name),
    route['project_terminal_sha256'] == sha256((project/'terminal.json').read_bytes()).hexdigest(),
    route['projection_sha256'] == sha256((project/'evidence/projection/manifest.json').read_bytes()).hexdigest(),
    route['request_sha256'] == sha256((project/'evidence/vision-request.json').read_bytes()).hexdigest(),
    route['backend'] in {'cpu', 'cuda'},
)
if not all(checks):
    raise SystemExit('Phase plan differs from the dispatched artifacts')
if route['backend'] == 'cuda' and route['gpu_terminal_sha256'] != sha256((vision/'terminal.json').read_bytes()).hexdigest():
    raise SystemExit('GPU terminal differs from the selected phase plan')
print(route['backend'])
PY
)
gpu=()
if [[ $backend == cuda ]]; then
  gpu=(--gpu-attempt "$vision" --policy "$policy" --policy-sha256 "$policy_sha")
fi
cp -- "$plan" "$artifacts/vision-plan.json"
cp -- "$project/evidence/source.json" "$artifacts/source.json"
cp -- "$anchors" "$artifacts/anchors.json"
cp -- "$project/evidence/projection/manifest.json" "$artifacts/projection.json"
sha256sum "$world" "$journal" "$lane/vision-handoff.py" "$media/"{media,inference,native,reason}.py \
  > "$artifacts/tools.sha256"
python3 -B "$lane/vision-handoff.py" assemble "$project/evidence/projection" "$project/evidence/vision-request.json" \
  "$artifacts/anchors.json" "$artifacts/native" "${gpu[@]}"
python3 -B "$media/reason.py" integrate "$artifacts/native/observations.json" "$artifacts/world" \
  --journal "$journal" --world "$world" --db "$artifacts/world.sqlite"
python3 -B "$journal" export "$artifacts/world.sqlite" "$world" > "$artifacts/world-events.jsonl"
