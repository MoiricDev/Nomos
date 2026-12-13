#!/usr/bin/env python3
"""Join frozen H1 component panels into strict descriptive adjudicator evidence."""
import hashlib,hmac,json,os
from pathlib import Path
B=Path('/data/violet/x29-runs');H=B/'h1/frozen-native-source-v1/predictions.jsonl';C=B/'h1/frozen-cogent-source-v1/predictions.jsonl';sha=lambda b:hashlib.sha256(b).hexdigest();h=H.read_bytes();c=C.read_bytes();assert sha(h)=='79868fe6f9243409d4cb0afd03f3565d316d84a68f520f6c024d20ecf7090498' and sha(c)=='350592a5198122efcaff83cfa06f884783946e457f4128484a9e43e41bc2d3d6'
t=json.loads((B/'custody/rule-native-v1/private.json').read_bytes())['truth'];cg=json.loads((B/'custody/cogent-source-census-v1/private/answers-roots.json').read_bytes());bt=json.loads((B/'custody/cogent-source-census-v1/private/all_B.json').read_bytes());bmap={x['id']:x['component'] for x in bt};assert len(bmap)==64 and len(set(bmap.values()))==13;known=dict(t)
for x in cg:
 if x['id'] in bmap:assert x['case']['split']=='B' and x['id'] not in known;known[x['id']]={'dataset':'cogent_b','gold':x['case']['answer']}
arms={'flat_off','flat_on','structured_off','structured_on','general_control'};pred={}
for blob in (h,c):
 for line in blob.splitlines():
  x=json.loads(line);i=x['id'];a=x['arm'];assert a in arms
  if i not in known:continue
  domain=known[i]['dataset'];assert x['dataset']==('cogent_raw_image' if domain=='cogent_b' else domain) and (i,a) not in pred;pred[i,a]=x
assert len(pred)==(32+84+64)*5
def cells(v):return isinstance(v,list) and bool(v) and all(isinstance(r,list) and bool(r) and len(r)==len(v[0]) and all(type(x) is int and 0<=x<=9 for x in r) for r in v)
def score(i,a):
 x=pred.get((i,a));t=known[i]
 if x is None:return 'infrastructure_failure'
 if x['status']!='answered':return 'candidate_failure'
 v=x['prediction'];g=t['gold'];d=t['dataset']
 if d=='conceptarc':correct=isinstance(v,list) and len(v)==3 and all(cells(z) for z in v) and v==g
 elif d=='cogs':correct=isinstance(v,str) and ' '.join(v.split())==' '.join(g.split())
 else:correct=isinstance(v,str) and v==g
 return {'score':int(correct)}
co=json.loads((B/'h1/native-source-v1/cohorts.json').read_bytes())['cohorts'];key=os.urandom(32);co['h1.cogent_b']=[{'id':i,'cluster':hmac.new(key,str(group).encode(),hashlib.sha256).hexdigest()[:24],'max':1} for i,group in bmap.items()];comparisons={}
for domain in ('conceptarc','cogs','cogent_b'):
 for label,control in [('operator_off','structured_off'),('direct','general_control')]:
  comps=[{'id':r['id'],'candidate':score(r['id'],'structured_on'),'control':score(r['id'],control)} for r in co['h1.'+domain]];comparisons[f'h1.{domain}.{label}']={'admitted':False,'evidence':'descriptive local native source; family independence, source budgets and competent comparator unqualified','rows':comps}
def put(p,v):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(json.dumps(v,sort_keys=True,separators=(',',':')).encode()+b'\n');f.flush();os.fsync(f.fileno())
out=B/'h1/all-native-grading-v1';os.umask(0o077);out.mkdir(mode=0o700);put(out/'cohorts.json',{'cohorts':co});put(out/'evidence.json',{'comparisons':comparisons,'gates':{}});print(json.dumps({p.name:sha(p.read_bytes()) for p in out.iterdir()},sort_keys=True))
