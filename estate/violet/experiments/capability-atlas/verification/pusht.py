#!/usr/bin/env python3
"""Independently reconstruct factual target MSE from frozen PushT vectors."""
import hashlib, json, math, sys
from pathlib import Path
root=Path('/data/violet/public-models/capability-atlas-01/latent')
a=root/'pusht-01.predictions.jsonl'; b=root/'pusht-encode-01.predictions.jsonl'
forecast=[json.loads(x) for x in a.read_text().splitlines()]; targets=[json.loads(x) for x in b.read_text().splitlines()]
assert len(forecast)==len(targets)==24 and [x['id'] for x in forecast]==[x['id'] for x in targets]
ids=[x['id'] for x in forecast]; assert len(set(ids))==24
mse=lambda x,y: sum((u-v)**2 for u,v in zip(x,y,strict=True))/len(y)
effects=[]
for f,t in zip(forecast,targets,strict=True):
 assert f['candidate_ids']==ids and len(f['plans'])==24
 assert f['plans'][ids.index(f['id'])]==f['controls']['native']
 assert len(t['targets'])==2 and all(len(v)==192 for v in t['targets'])
 target=t['targets'][1]; n=mse(f['controls']['native'][1],target); p=mse(f['controls']['persistence'][1],target)
 effects.append({'id':f['id'],'native_mse':n,'persistence_mse':p,'persistence_minus_native':p-n})
wins=sum(x['persistence_minus_native']>0 for x in effects); losses=sum(x['persistence_minus_native']<0 for x in effects); ties=24-wins-losses
result={'candidate_commit':'e7a2008de455a2c67853cd094057f14a3457e18c','forecast_sha256':hashlib.sha256(a.read_bytes()).hexdigest(),'target_sha256':hashlib.sha256(b.read_bytes()).hexdigest(),'effects':effects,'wins':wins,'losses':losses,'ties':ties,'one_sided_p':sum(math.comb(wins+losses,k) for k in range(wins,wins+losses+1))/2**(wins+losses),'mean_difference':sum(x['persistence_minus_native'] for x in effects)/24}
Path(sys.argv[1]).write_text(json.dumps(result,indent=2)+'\n')
