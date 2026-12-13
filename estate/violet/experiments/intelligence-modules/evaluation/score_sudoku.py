#!/usr/bin/env python3
"""Score model boards against constraints, clues and published solution."""
import argparse,hashlib,json,pickle
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--inputs',required=True);p.add_argument('--solutions',required=True);p.add_argument('--predictions',required=True);p.add_argument('--output',required=True);a=p.parse_args()
def rows(p):return [json.loads(s) for s in Path(p).read_text().splitlines()]
boards=rows(a.inputs); preds=rows(a.predictions);assert len({x['id'] for x in preds})==len(preds) and {x['id'] for x in preds}=={x['id'] for x in boards}
preds={p['id']:p['prediction']['cells'] for p in preds}
with open(a.solutions,'rb') as f: sols=pickle.load(f)
result=[]
for i,b in enumerate(boards):
    src=b['case']['cells']; solution=''.join(str(x) for x in sols[i] if x not in (10,11)); assert len(solution)==81
    output=preds[b['id']]; shape=len(output)==81 and all('1'<=x<='9' for x in output)
    clues=shape and all(s=='0' or s==o for s,o in zip(src,output))
    units=([list(range(r*9,r*9+9)) for r in range(9)]+[[r*9+c for r in range(9)] for c in range(9)]+[[r*9+c for r in range(br,br+3) for c in range(bc,bc+3)] for br in (0,3,6) for bc in (0,3,6)])
    valid=shape and all({output[x] for x in u}==set('123456789') for u in units)
    result.append({'id':b['id'],'shape':shape,'clues_preserved':clues,'valid_grid':valid,'solved':bool(clues and valid),'published_solution_match':output==solution,'cell_correct':sum(x==y for x,y in zip(output,solution))/81 if shape else 0})
report={'counts':{k:sum(r[k] for r in result) for k in ('shape','clues_preserved','valid_grid','solved','published_solution_match')},'mean_cell_accuracy':sum(r['cell_correct'] for r in result)/len(result),'rows':result,'hashes':{k:hashlib.sha256(Path(v).read_bytes()).hexdigest() for k,v in [('inputs',a.inputs),('solutions',a.solutions),('predictions',a.predictions)]}}
Path(a.output).write_text(json.dumps(report,indent=2)+'\n')
