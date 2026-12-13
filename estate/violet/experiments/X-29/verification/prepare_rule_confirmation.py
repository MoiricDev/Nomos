#!/usr/bin/env python3
"""Prepare original source-disjoint rule roots only after candidate identity freeze."""
import hashlib,hmac,json,os,sys
from pathlib import Path
assert len(sys.argv)==3,'identity JSON path and expected identity hash required'
identity=Path(sys.argv[1]).read_bytes();assert hashlib.sha256(identity).hexdigest()==sys.argv[2];selection=Path('/data/violet/x29-runs/custody/rules-v1/private.json');source=json.loads(selection.read_bytes())['panels'];D=Path('/data/violet/x29-runs/custody/rule-native-v1');P=Path('/data/violet/x29-runs/h1/native-source-v1')
def b(x):return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def put(p,v):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(v);f.flush();os.fsync(f.fileno())
key=os.urandom(32);salt=os.urandom(32)
def tag(domain,value):return hmac.new(key,domain.encode()+b'\0'+b(value),hashlib.sha256).hexdigest()[:24]
items=[('conceptarc',x) for x in source['conceptarc_confirmation']]+[('cogs',x) for x in source['cogs_confirmation']];assert len(items)==116
arms=('flat_off','flat_on','structured_off','structured_on','general_control');rows=[];truth={};cohorts={'h1.conceptarc':[],'h1.cogs':[]}
for dataset,x in items:
 rid=tag('root',[dataset,x['root']]);cluster=tag('family',[dataset,x['family'] if dataset=='conceptarc' else x['category']]);assert rid not in truth;truth[rid]={'dataset':dataset,'gold':x['gold'],'cluster':cluster};cohorts['h1.'+dataset].append({'id':rid,'cluster':cluster,'max':1})
 for arm in arms:
  if dataset=='conceptarc':
   e=x['evidence'];e={'demonstrations':[{'input':{'rows':d['input']},'output':{'rows':d['output']}} for d in e['train']],'queries':[{'rows':t} for t in e['test']]} if arm.startswith('structured') else e
  else:e={'tokens':x['sentence'].split()} if arm.startswith('structured') else x['sentence']
  rows.append({'id':rid,'case':{'dataset':dataset,'arm':arm,'evidence':e}})
rows.sort(key=lambda x:tag('order',[x['id'],x['case']['arm']]));assert len(rows)==580
payload=b'\n'.join(b(x) for x in rows)+b'\n';cohort=b({'cohorts':cohorts})+b'\n';private=b({'truth':truth,'key':key.hex(),'salt':salt.hex()})+b'\n';out={'input_sha256':sha(payload),'cohorts_sha256':sha(cohort),'selection_commitment_sha256':sha((selection.parent/'commitment.json').read_bytes()),'candidate_identity_sha256':sha(identity),'scorer_sha256':sha((Path(__file__).parent/'src/bin/h1-native-score.rs').read_bytes()),'truth_commitment':sha(b'h1-truth\0'+salt+private),'salt_sha256':sha(salt),'counts':{'conceptarc':32,'cogs':84,'arms':5,'rows':580},'scope':'Descriptive native source roots only; named concepts/grammar families recur, competent matched comparator and composite gates unavailable.'};os.umask(0o077);D.mkdir(mode=0o700);P.mkdir(mode=0o700);put(D/'private.json',private);put(P/'input.jsonl',payload);put(P/'cohorts.json',cohort);put(P/'manifest.json',b(out)+b'\n');print(json.dumps({'manifest_sha256':sha((P/'manifest.json').read_bytes()),'input_sha256':sha(payload),'cohorts_sha256':sha(cohort)},sort_keys=True))
