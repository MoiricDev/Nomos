#!/usr/bin/env python3
"""Export blinded native memory outcomes only after panel-wide qualification."""
import hashlib,hmac,json,os,sys
from pathlib import Path
B=Path('/data/violet/x29-runs');raw=Path(sys.argv[1]).read_bytes();assert hashlib.sha256(raw).hexdigest()==sys.argv[2];private=json.loads((B/'custody/longmem-native-judge-v1/private.json').read_bytes());mapping=private['mapping'];answers={}
for line in raw.splitlines():
 x=json.loads(line);assert set(x)=={'id','response'} and x['id'] in mapping and x['id'] not in answers;v=x['response'].strip().lower();assert v in ('yes','no');answers[x['id']]=v
assert set(answers)==set(mapping);study={v['ident']:answers[k] for k,v in mapping.items() if v['kind']=='study'}
for k,v in mapping.items():
 if v['kind'] in ('calibration','calibration-duplicate'):assert answers[k]==v['expected']
 if v['kind']=='study-duplicate':assert answers[k]==study[v['ident']]
summary=json.loads((B/'custody/longmem-native-judge-v1/score.json').read_bytes());assert summary['panel_available'] and summary['calibration_pass'] and summary['study_repeat_pass'];roster=json.loads((B/'custody/h3-native-release-v1/private.json').read_bytes())['longmem'];assert len(roster)==60
results={};arms=('flat-off','flat-on','structured-off','structured-on','guarded-timestamp')
for o in private['outcomes']:
 root=o['root'];arm=o['arm'];assert root in roster and arm in arms and (root,arm) not in results
 d=o['determination'];results[root,arm]=({'score':int(study[o['group_id']]=='yes')} if d=='semantic' else {'score':1} if d=='exact_positive' else d)
assert len(results)==300
key=os.urandom(32);cohort=[{'id':rid,'cluster':hmac.new(key,str(data['component']).encode(),hashlib.sha256).hexdigest()[:24],'max':1} for rid,data in roster.items()];assert len({r['cluster'] for r in cohort})==8
comparisons={'h3.longmemeval.flat_off':{'admitted':False,'evidence':'independent calibrated alternative judge; native histories share sessions and correction controls unavailable','rows':[{'id':r['id'],'candidate':results[r['id'],'structured-on'],'control':results[r['id'],'flat-off']} for r in cohort]}}
def put(p,v):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(json.dumps(v,sort_keys=True,separators=(',',':')).encode()+b'\n');f.flush();os.fsync(f.fileno())
out=B/'h3/longmem-independent-v1';os.umask(0o077);out.mkdir(mode=0o700);put(out/'cohorts.json',{'cohorts':{'h3.longmemeval':cohort}});put(out/'evidence.json',{'comparisons':comparisons,'gates':{}});print(json.dumps({p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in out.iterdir()},sort_keys=True))
