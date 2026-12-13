#!/usr/bin/env python3
"""Score frozen typed summaries against held-out XSum references."""
import argparse, hashlib, json, re
from pathlib import Path
from rouge_score import rouge_scorer

p=argparse.ArgumentParser();p.add_argument('--inputs',required=True);p.add_argument('--refs',required=True);p.add_argument('--prediction',action='append',default=[],help='name=path');p.add_argument('--output',required=True);a=p.parse_args()
def read(path):
    rows=[json.loads(s) for s in Path(path).read_text().splitlines()]; assert len(rows)==len({r['id'] for r in rows});return rows
articles=read(a.inputs);refs={r['id']:r['summary'] for r in read(a.refs)}
assert set(refs)=={r['id'] for r in articles}
def first_sentence(text):
    return re.split(r'(?<=[.!?])\s+',text.strip(),maxsplit=1)[0]
arms={'lead':{r['id']:first_sentence(r['case']['text']) for r in articles}}
hashes={'inputs':hashlib.sha256(Path(a.inputs).read_bytes()).hexdigest(),'refs':hashlib.sha256(Path(a.refs).read_bytes()).hexdigest()}
for pair in a.prediction:
    name,path=pair.split('=',1); rows=read(path); assert {x['id'] for x in rows}==set(refs)
    arms[name]={x['id']:x['prediction']['text'] for x in rows};hashes[name]=hashlib.sha256(Path(path).read_bytes()).hexdigest()
scorer=rouge_scorer.RougeScorer(['rouge1','rouge2','rougeL'],use_stemmer=True)
result={'configuration':'rouge-score 0.1.2, stemmer=true, per-example F1 and macro mean *100; lead splits at first punctuation .!? followed by whitespace','hashes':hashes,'arms':{},'paired':{}}
for name,arm in arms.items():
    rows=[]
    for arow in articles:
        id=arow['id'];scores=scorer.score(refs[id],arm[id]);rows.append({'id':id,**{k:v.fmeasure*100 for k,v in scores.items()}})
    result['arms'][name]={'per_case':rows,'mean':{k:sum(row[k] for row in rows)/len(rows) for k in ('rouge1','rouge2','rougeL')}}
for name in arms:
    if name=='lead':continue
    for other in arms:
        if other==name or (other!='lead' and f'{other}-vs-{name}' in result['paired']):continue
        left=result['arms'][name]['per_case'];right=result['arms'][other]['per_case'];diff=[l['rougeL']-r['rougeL'] for l,r in zip(left,right)];result['paired'][f'{name}-vs-{other}']={'mean_difference':{k:sum(l[k]-r[k] for l,r in zip(left,right))/len(left) for k in ('rouge1','rouge2','rougeL')},'rougeL_win_tie_loss':[sum(d>1e-9 for d in diff),sum(abs(d)<=1e-9 for d in diff),sum(d< -1e-9 for d in diff)]}
Path(a.output).write_text(json.dumps(result,indent=2)+'\n')
