#!/usr/bin/env python3
import hashlib,hmac,json,os
from pathlib import Path
D=Path('/data/violet/x29-runs/custody/cladder-v1-attempt2');O=D/'delivery-v1';root=json.loads((D/'private.json').read_bytes());items=root['selected']['confirmation'];key=os.urandom(32);salt=os.urandom(32)
def b(x):return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def put(p,data):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(data);f.flush();os.fsync(f.fileno())
if len(items)%2:raise SystemExit('cannot balance arm order')
os.umask(0o077);O.mkdir(mode=0o700);rows=[];truth={}
for i,item in enumerate(items):
 opaque=hmac.new(key,b'id\0'+str(i).encode(),hashlib.sha256).hexdigest()[:24]
 rows.append({'id':opaque,**{k:item[k] for k in ('background','given_info','question')}})
 truth[opaque]={'answer':item['answer'],'rung':item['rung'],'graph_id':item['graph_id'],'story_id':item['story_id'],'model_id':item['model_id']}
order={r['id']:('causal' if i%2==0 else 'association') for i,r in enumerate(rows)}
source=b'\n'.join(b(x) for x in rows)+b'\n';orderbytes=b(order)+b'\n';put(O/'input.jsonl',source);put(O/'order.json',orderbytes);put(O/'private-map.json',b({'truth':truth,'salt':salt.hex(),'key':key.hex()})+b'\n')
commit={'source_selection_sha256':sha((D/'commitment.json').read_bytes()),'n':len(rows),'input_commitment':sha(b'input\0'+salt+source),'order_commitment':sha(b'order\0'+salt+orderbytes),'salt_hash':sha(salt),'candidate_source_commit':'efe767c4791ff46074d2269cdf71d5212a774786','candidate_sha256':'44636353e1e10175827647acf49f08d50fa72e64224bb9cc6144955a99d3e0e0','scope':'Descriptive source-label scoring only; topology independence unresolved; hidden data not released.'};put(O/'commitment.json',b(commit)+b'\n');print(json.dumps({'count':len(rows),'delivery_commitment_sha256':sha((O/'commitment.json').read_bytes())},sort_keys=True))
