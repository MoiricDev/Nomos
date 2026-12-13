#!/usr/bin/env python3
"""Reconstruct coding paired outcomes from frozen native test verdict mapping."""
import hashlib,json,math,sys
from pathlib import Path
root=Path('/data/violet/public-models/capability-atlas-01/coding'); p=root/'grade-replay-02/native-scores.jsonl'; rows=[json.loads(s) for s in p.read_text().splitlines()]
assert len(rows)==30 and len({r['case']['id'] for r in rows})==30
result={'scores_sha256':hashlib.sha256(p.read_bytes()).hexdigest(),'contrasts':{}}
for name,group,a,b in [('H8','opendcoder','real','neutral'),('H9_parent','qwen-coder-instruct','target','parent'),('H9_sham','qwen-coder-instruct','target','sham')]:
 cases=[]
 for r in rows:
  verdicts=r['case']['native']; aa=r[group][a]; bb=r[group][b]
  assert aa['native']==verdicts[aa['operator']] and bb['native']==verdicts[bb['operator']]
  cases.append({'id':r['case']['id'],'a_pass':verdicts[aa['operator']]=='pass','b_pass':verdicts[bb['operator']]=='pass'})
 wins=sum(c['a_pass'] and not c['b_pass'] for c in cases); losses=sum(c['b_pass'] and not c['a_pass'] for c in cases); n=wins+losses
 result['contrasts'][name]={'cases':cases,'a_pass':sum(c['a_pass'] for c in cases),'b_pass':sum(c['b_pass'] for c in cases),'wins':wins,'losses':losses,'ties':30-n,'one_sided_p':sum(math.comb(n,k) for k in range(wins,n+1))/2**n}
Path(sys.argv[1]).write_text(json.dumps(result,indent=2)+'\n')
