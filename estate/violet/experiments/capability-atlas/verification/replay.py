#!/usr/bin/env python3
"""Compare fresh-process sequence replays with shard one."""
import hashlib,json,math,sys
from pathlib import Path
root=Path('/data/violet/public-models/capability-atlas-01/sequence'); out={}
for model in ('gpt2','mamba'):
 p=root/f'{model}-1/predictions.jsonl'; q=root/f'{model}-replay/predictions.jsonl'
 a=[json.loads(s) for s in p.read_text().splitlines()]; b=[json.loads(s) for s in q.read_text().splitlines()]
 assert len(a)==len(b)==5
 assert all(a[0]['states'][k]['sha256']==b[0]['states'][k]['sha256'] for k in ('baseline','zeroed','sham','restored'))
 maxdiff=0
 for x,y in zip(a[1:],b[1:],strict=True):
  assert x['id']==y['id'] and x['token_sha256']==y['token_sha256'] and x['prefix_sha256']==y['prefix_sha256']
  for arm in ('baseline','zeroed','sham','restored'):
   for metric, size in [('prefix_nats','prefix_bytes'),('intact_suffix_nats','suffix_bytes'),('rotated_suffix_nats','suffix_bytes')]:
    maxdiff=max(maxdiff,abs(x['scores'][arm][metric]-y['scores'][arm][metric])/(x[size]*math.log(2)))
 assert maxdiff <= 1e-6
 out[model]={'main_sha256':hashlib.sha256(p.read_bytes()).hexdigest(),'replay_sha256':hashlib.sha256(q.read_bytes()).hexdigest(),'cases':4,'max_bpb_difference':maxdiff,'token_and_tensor_hashes_match':True}
Path(sys.argv[1]).write_text(json.dumps(out,indent=2)+'\n')
