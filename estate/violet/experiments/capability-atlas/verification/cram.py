#!/usr/bin/env python3
"""Read frozen CRAM energies and scorer-only keys; publish paired effects only."""
import hashlib,json,math,sys
from pathlib import Path
root=Path('/data/violet/public-models/capability-atlas-01/structured')
result={}
for task in ('sudoku','graph','maze_unique'):
 p=root/f'cram-{task}-01.json'; k=root/'fixture-01'/f'{task}.cram.keys.jsonl'
 if not p.is_file(): continue
 x=json.loads(p.read_text()); keys=[json.loads(s) for s in k.read_text().splitlines()]
 assert len(keys)==len(x['ids'])==32 and [v['id'] for v in keys]==x['ids']
 e={name:arm['energies'] for name,arm in x['arms'].items()}
 assert all(len(v)==64 for v in e.values())
 effects=[]
 for i in range(16,32):
  truth=keys[i]['choice']; assert truth in (0,1)
  record={'id':x['ids'][i]}
  for name in ('baseline','zero'):
   a,b=e[name][2*i:2*i+2]; record[name+'_tie']=a==b
   record[name+'_correct']=(0 if a<=b else 1)==truth
  effects.append(record)
 wins=sum(v['baseline_correct'] and not v['zero_correct'] for v in effects); losses=sum(v['zero_correct'] and not v['baseline_correct'] for v in effects)
 result[task]={'source_sha256':hashlib.sha256(p.read_bytes()).hexdigest(),'key_sha256':hashlib.sha256(k.read_bytes()).hexdigest(),'effects':effects,'wins':wins,'losses':losses,'ties':16-wins-losses,'one_sided_p':sum(math.comb(wins+losses,j) for j in range(wins,wins+losses+1))/2**(wins+losses),'restore_bit_exact':e['baseline']==e['restore'],'max_midpoint_error':max(abs(h-(b+z)/2) for b,h,z in zip(e['baseline'],e['half'],e['zero'],strict=True)),'max_zero_reconstruction_error':max(abs(a-b) for a,b in zip(e['zero'],x['independent_zero'],strict=True))}
Path(sys.argv[1]).write_text(json.dumps(result,indent=2)+'\n')
