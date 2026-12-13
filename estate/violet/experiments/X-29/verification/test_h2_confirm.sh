#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR=/data/violet/x29-runs/custody/h2-confirm-target
cargo build --offline --locked --bin h2-confirm-score
work=$(mktemp -d /data/violet/x29-runs/custody/h2-scorer-test.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
cat > "$work/key" <<'JSON'
{"truth":{"a":{"answer":"yes","rung":"2","opaque_root":"u","opaque_topology":"x"},"b":{"answer":"no","rung":"2","opaque_root":"v","opaque_topology":"y"},"c":{"answer":"yes","rung":"3","opaque_root":"u","opaque_topology":"x"}}}
JSON
cat > "$work/pred" <<'JSON'
{"id":"a","causal":"yes","association":"no"}
{"id":"b","causal":"error:invalid","association":"no"}
JSON
"$CARGO_TARGET_DIR/debug/h2-confirm-score" "$work/key" "$work/pred" > "$work/out"
python3 - "$work/out" <<'PY'
import json,sys
x=json.load(open(sys.argv[1]));r=x['comparisons']['h2.rung2.operator_off'];assert not r['admitted'];p={y['id']:y for y in r['rows']};assert (p['u']['candidate']['score'],p['u']['control']['score'])==(1,0);assert (p['v']['candidate']['score'],p['v']['control']['score'])==(0,1);r=x['comparisons']['h2.rung3.operator_off']['rows'][0];assert (r['candidate']['score'],r['control']['score'])==(0,0)
PY
cat "$work/pred" "$work/pred" > "$work/duplicate"
if "$CARGO_TARGET_DIR/debug/h2-confirm-score" "$work/key" "$work/duplicate" >/dev/null 2>&1; then echo 'duplicate was accepted' >&2; exit 1; fi
printf '{"id":"unknown"}\n' > "$work/unknown"
if "$CARGO_TARGET_DIR/debug/h2-confirm-score" "$work/key" "$work/unknown" >/dev/null 2>&1; then echo 'unknown ID was accepted' >&2; exit 1; fi
sha256sum "$CARGO_TARGET_DIR/debug/h2-confirm-score" src/bin/h2-confirm-score.rs
