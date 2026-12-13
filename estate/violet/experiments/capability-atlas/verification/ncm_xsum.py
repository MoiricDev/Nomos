#!/usr/bin/env python3
"""Reconstruct paired ROUGE-L contrast from scorer's per-case records."""
import hashlib,json,math,sys
from pathlib import Path
p=Path('/data/violet/public-models/capability-atlas-01/ncm/xsum-score-02.json'); x=json.loads(p.read_text())
a=x['arms']['native']['per_case']; b=x['arms']['lead']['per_case']; assert len(a)==len(b)==8 and [v['id'] for v in a]==[v['id'] for v in b]
cases=[{'id':u['id'],'native':u['rougeL'],'lead':v['rougeL'],'difference':u['rougeL']-v['rougeL']} for u,v in zip(a,b,strict=True)]
wins=sum(r['difference']>1e-9 for r in cases); losses=sum(r['difference']< -1e-9 for r in cases); n=wins+losses
out={'scored_file_sha256':hashlib.sha256(p.read_bytes()).hexdigest(),'cases':cases,'mean_difference':sum(r['difference'] for r in cases)/8,'wins':wins,'losses':losses,'ties':8-n,'one_sided_p':sum(math.comb(n,k) for k in range(wins,n+1))/2**n}
Path(sys.argv[1]).write_text(json.dumps(out,indent=2)+'\n')
