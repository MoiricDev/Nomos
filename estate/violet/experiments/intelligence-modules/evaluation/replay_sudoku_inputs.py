#!/usr/bin/env python3
"""Check frozen native inputs against released board IDs and digest artifacts."""
import hashlib,json,pickle,sys
from pathlib import Path
puzzles,trace,output=map(Path,sys.argv[1:])
with puzzles.open('rb') as f: boards=pickle.load(f)
rows=[json.loads(x) for x in trace.read_text().splitlines()]
checks=[{'id':r['id'],'native_prefix_equal':r['prefix_ids']==boards[i]} for i,r in enumerate(rows)]
assert len(checks)==16 and all(x['native_prefix_equal'] for x in checks)
output.write_text(json.dumps({'checks':checks,'input_sha256':hashlib.sha256(puzzles.read_bytes()).hexdigest(),'trace_sha256':hashlib.sha256(trace.read_bytes()).hexdigest()},indent=2)+'\n')
