#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR=/data/violet/x29-runs/custody/h1-native-target
cargo build --offline --locked --bin h1-native-score
work=$(mktemp -d /data/violet/x29-runs/custody/h1-native-test.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
printf '%s\n' '{"truth":{"a":{"dataset":"cogs","gold":"walk ( x )"},"b":{"dataset":"conceptarc","gold":[[[1]]]}}}' > "$work/key"
printf '%s\n' '{"id":"a","dataset":"cogs","arm":"structured_on","status":"answered","prediction":"walk   ( x )"}' '{"id":"a","dataset":"cogs","arm":"structured_off","status":"abstained","prediction":null}' '{"id":"b","dataset":"conceptarc","arm":"structured_on","status":"answered","prediction":[[[1]]]}' > "$work/pred"
"$CARGO_TARGET_DIR/debug/h1-native-score" "$work/key" "$work/pred" > "$work/out"
python3 - "$work/out" <<'PY'
import json,sys
x=json.load(open(sys.argv[1]));assert set(x)=={'comparisons','gates'};a=x['comparisons']['h1.cogs.operator_off']['rows'][0];assert a['candidate']=={'score':1} and a['control']=='candidate_failure';b=x['comparisons']['h1.conceptarc.operator_off']['rows'][0];assert b['candidate']=={'score':1} and b['control']=='infrastructure_failure';assert not x['comparisons']['h1.cogs.operator_off']['admitted']
PY
sha256sum "$CARGO_TARGET_DIR/debug/h1-native-score" src/bin/h1-native-score.rs
