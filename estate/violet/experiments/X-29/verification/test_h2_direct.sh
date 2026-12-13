#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR=/data/violet/x29-runs/custody/h2-direct-target
cargo build --offline --locked --bin h2-direct-confirm-score
work=$(mktemp -d /data/violet/x29-runs/custody/h2-direct-test.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
printf '%s\n' '{"truth":{"a":{"answer":"yes","rung":"2"},"b":{"answer":"no","rung":"2"},"c":{"answer":"yes","rung":"3"}}}' > "$work/key"
printf '%s\n' '{"id":"a","direct":"yes"}' '{"id":"b","direct":"invalid"}' > "$work/pred"
"$CARGO_TARGET_DIR/debug/h2-direct-confirm-score" "$work/key" "$work/pred" > "$work/out"
python3 - "$work/out" <<'PY'
import json,sys
x=json.load(open(sys.argv[1]));assert x['rung_n_correct_invalid_yes_missing']['2']==[2,1,1,1,0];assert x['rung_n_correct_invalid_yes_missing']['3']==[1,0,1,0,1]
PY
cat "$work/pred" "$work/pred" > "$work/duplicate"
if "$CARGO_TARGET_DIR/debug/h2-direct-confirm-score" "$work/key" "$work/duplicate" >/dev/null 2>&1; then exit 1; fi
sha256sum "$CARGO_TARGET_DIR/debug/h2-direct-confirm-score" src/bin/h2-direct-confirm-score.rs
