#!/usr/bin/env python3
"""Freeze all 300 assigned local native source outcome cells."""
import hashlib,json,os
from pathlib import Path
B=Path('/data/violet/x29-runs');p=B/'h3/longmem-sealed-policy/predictions.jsonl';expected='1088acffba45999a744968733efe5dae93ff66f0881ba3a5878b02d0e44a4c81';raw=p.read_bytes();assert hashlib.sha256(raw).hexdigest()==expected;keys=json.loads((B/'custody/h3-native-release-v1/private.json').read_bytes())['longmem'];assert len(keys)==60;arms={'flat-off','flat-on','structured-off','structured-on','guarded-timestamp'};seen=set();rows=[]
for line in raw.splitlines():
 x=json.loads(line);root=x['root'];arm=x['policy'];assert root in keys and arm in arms and (root,arm) not in seen;seen.add((root,arm));r=x['result'];assert r['status']=='answered' and isinstance(r['hypothesis'],str);rows.append({'root':root,'arm':arm,'status':'ok','response':r['hypothesis']})
assert len(rows)==300 and all((r,a) in seen for r in keys for a in arms)
out=b'\n'.join(json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode() for x in rows)+b'\n';dest=B/'custody/longmem-native-normalized-v1.jsonl';fd=os.open(dest,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
with os.fdopen(fd,'wb') as f:f.write(out);f.flush();os.fsync(f.fileno())
print(json.dumps({'assigned':300,'sha256':hashlib.sha256(out).hexdigest(),'source_predictions_sha256':expected}))
