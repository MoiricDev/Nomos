#!/usr/bin/env python3
"""Freeze all 32 assigned local/hosted developmental outcome cells."""
import hashlib,json,os
from pathlib import Path
B=Path('/data/violet/x29-runs');p=B/'h3/longmem-development-grounded/predictions.jsonl';a=B/'admission/h3-native-development-v1/longmem-root-000.json';b=B/'admission/h3-native-development-v1/longmem-root-001.json';expected={p:'b3a12f2dfdff4a28d6fbc494fe3d3372a9c55184f05163a2c3a223ad53cc5460',a:'72fa9f2079ce957fecb8422ed973023a338cd9be6ff12126adcdcd23bfa287db',b:'6d6f611f24c9c0aec43b6f040eb1917fc26d0a7c4fe55a989841b19a4c718f58'}
for x,h in expected.items():assert hashlib.sha256(x.read_bytes()).hexdigest()==h
rows=[];seen=set();arms={'flat-off','flat-on','structured-off','structured-on','guarded-timestamp'}
for line in p.read_bytes().splitlines():
 x=json.loads(line);root=x['root'].replace('root-','dev-');arm=x['policy'];assert root in {f'dev-{i:03}' for i in range(6)} and arm in arms and (root,arm) not in seen;seen.add((root,arm));result=x['result'];assert result['status']=='answered' and isinstance(result['hypothesis'],str);rows.append({'root':root,'arm':arm,'status':'ok','response':result['hypothesis']})
assert len(rows)==30
for i,x in enumerate((a,b)):
 q=json.loads(x.read_bytes());assert q['root']==f'root-{i:03}' and q['status']=='incomplete';rows.append({'root':f'dev-{i:03}','arm':'hosted-luna','status':'candidate_failure','response':None})
raw=b'\n'.join(json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode() for x in rows)+b'\n';out=B/'custody/longmem-dev-normalized-v1.jsonl';fd=os.open(out,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
with os.fdopen(fd,'wb') as f:f.write(raw);f.flush();os.fsync(f.fileno())
print(json.dumps({'assigned':32,'local':30,'hosted_protocol_failure':2,'sha256':hashlib.sha256(raw).hexdigest()}))
