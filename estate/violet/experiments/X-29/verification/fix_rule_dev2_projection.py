#!/usr/bin/env python3
"""Repair the dev2 flat COGS transport shape; preserve all IDs and content."""
import hashlib,json,os
from pathlib import Path
p=Path('/data/violet/x29-runs/h1/dev-v2/requests.jsonl');raw=p.read_bytes();assert hashlib.sha256(raw).hexdigest()=='c070f0e59846defab05b973a372d2a4a8efd049f5782aaabb8384122f1fc8c44'
rows=[json.loads(x) for x in raw.splitlines()];changed=0
for x in rows:
 c=x['case']
 if c['dataset']=='cogs' and c['arm'] in ('flat_off','flat_on','general_control'):
  assert set(c['evidence'])=={'sentence'} and isinstance(c['evidence']['sentence'],str);c['evidence']=c['evidence']['sentence'];changed+=1
assert len(rows)==500 and changed==252
enc=lambda x:json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode();out=b'\n'.join(enc(x) for x in rows)+b'\n';dst=p.parent/'requests-corrected.jsonl';fd=os.open(dst,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o400)
with os.fdopen(fd,'wb') as f:f.write(out);f.flush();os.fsync(f.fileno())
print(json.dumps({'count':len(rows),'corrected':changed,'input_sha256':hashlib.sha256(raw).hexdigest(),'output_sha256':hashlib.sha256(out).hexdigest()}))
