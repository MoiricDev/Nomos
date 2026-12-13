#!/usr/bin/env python3
"""Score frozen latent answers against isolated reference records."""
import hashlib,json,math,sys
from pathlib import Path
root=Path('/data/violet/public-models/capability-atlas-01/latent'); result={}
for task in ('prontoqa_boolean','gsm8k_numeric'):
 p=root/f'{task}-01.predictions.jsonl'; r=root/f'{task}.refs.jsonl'
 if not p.is_file(): continue
 pred=[json.loads(x) for x in p.read_text().splitlines()]; refs=[json.loads(x) for x in r.read_text().splitlines()]
 if len(pred)!=48: continue
 assert len(refs)==48 and [x['id'] for x in pred]==[x['id'] for x in refs]
 cases=[]
 for x,y in zip(pred,refs,strict=True):
  row={'id':x['id']}
  for arm,value in x['arms'].items():
   answer=value['answer']; ref=y['answer']; row[arm]=answer is not None and (type(answer)==type(ref) if task=='prontoqa_boolean' else type(answer) in (int,float)) and answer==ref
  cases.append(row)
 wins=sum(c['native'] and not c['zero'] for c in cases); losses=sum(c['zero'] and not c['native'] for c in cases); n=wins+losses
 tail=sum(math.comb(n,k) for k in range(min(wins,losses)+1))/2**n
 result[task]={'predictions_sha256':hashlib.sha256(p.read_bytes()).hexdigest(),'refs_sha256':hashlib.sha256(r.read_bytes()).hexdigest(),'cases':cases,'native_only':wins,'zero_only':losses,'ties':48-n,'two_sided_p':min(1.,2*tail)}
Path(sys.argv[1]).write_text(json.dumps(result,indent=2)+'\n')
