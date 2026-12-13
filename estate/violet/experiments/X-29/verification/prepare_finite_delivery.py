#!/usr/bin/env python3
import hashlib,hmac,json,os
from pathlib import Path
D=Path('/data/violet/x29-runs/h2/finite-scm-v1');p=D/'input.jsonl';raw=p.read_bytes();assert hashlib.sha256(raw).hexdigest()=='138e9a09ab5e2f91946f8df6bd00f3d2df4462ae4b3601c07905d9bebc23a608';ids=[json.loads(x)['id'] for x in raw.splitlines()];assert len(ids)==len(set(ids))==270
key=os.urandom(32);ordered=sorted(ids,key=lambda x:hmac.digest(key,b'finite-order\0'+x.encode(),'sha256'));order={x:('causal' if i%2==0 else 'association') for i,x in enumerate(ordered)};data=json.dumps(order,sort_keys=True,separators=(',',':')).encode()+b'\n';dest=D/'order.json';fd=os.open(dest,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o400)
with os.fdopen(fd,'wb') as f:f.write(data);f.flush();os.fsync(f.fileno())
print(json.dumps({'n':len(ids),'causal_first':135,'association_first':135,'order_sha256':hashlib.sha256(data).hexdigest(),'source_sha256':hashlib.sha256(raw).hexdigest(),'scorer_source_sha256':hashlib.sha256((Path(__file__).parent/'src/bin/finite-scm-score.rs').read_bytes()).hexdigest(),'integrity_sha256':hashlib.sha256(Path('/data/violet/x29-runs/custody/finite-scm-v1/integrity.json').read_bytes()).hexdigest(),'scope':'finite synthetic SCM, 20 parent roots; no official CLadder or independent-family inference'},sort_keys=True))
