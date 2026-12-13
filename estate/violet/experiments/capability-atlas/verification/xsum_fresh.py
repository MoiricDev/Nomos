#!/usr/bin/env python3
"""Independently verify source-row IDs, text projections and old-slice exclusion."""
import hashlib,json,sys
from pathlib import Path
import pyarrow.parquet as pq
root=Path('/data/violet/public-models/capability-atlas-01'); src=root/'sequence/xsum-test.parquet'; rows=pq.read_table(src,columns=['id','document']).to_pylist()
assert hashlib.sha256(src.read_bytes()).hexdigest()=='224e9dbc6fed987759c1954603b43cb280b8d475d78893779130aa707d967ed7'
old={x['id'] for x in rows[:16]}; source={x['id']:x['document'] for x in rows}; out={}
for label,files in [('sequence',[root/'sequence/shard-1.jsonl',root/'sequence/shard-2.jsonl']),('ncm',[root/'ncm/panels/cases/xsum.jsonl'])]:
 cases=[json.loads(s) for p in files for s in p.read_text().splitlines()]; ids=[c['id'] for c in cases]
 assert len(ids)==len(set(ids))==8 and not set(ids)&old
 assert all(c['id'] in source and source[c['id']].startswith(c['case']['text']) for c in cases)
 out[label]={'ids':ids,'previous_overlap':0,'all_exact_source_prefixes':True,'files':{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in files}}
out['between_panel_overlap']=sorted(set(out['sequence']['ids']) & set(out['ncm']['ids']))
Path(sys.argv[1]).write_text(json.dumps(out,indent=2)+'\n')
