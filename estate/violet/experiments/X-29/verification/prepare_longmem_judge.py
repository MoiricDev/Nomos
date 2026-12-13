#!/usr/bin/env python3
"""Assemble frozen anonymous development judge packets; never publish custody map."""
import ast,hashlib,hmac,json,math,os,sys,unicodedata
from pathlib import Path
if len(sys.argv)!=3:raise SystemExit('expected normalized response JSONL and SHA-256')
respfile=Path(sys.argv[1]); raw=respfile.read_bytes();assert hashlib.sha256(raw).hexdigest()==sys.argv[2]
SRC=Path('/data/violet/x29-runs/h3/source/longmemeval_s_cleaned.json');QA=Path('/data/violet/x29-runs/h3/source/LongMemEval-9e0b455f4ef0e2ab8f2e582289761153549043fc/src/evaluation/evaluate_qa.py');CAL=Path('/data/violet/x29-work/qualifier/experiments/X-29/longmem-grading/calibration.json');OUT=Path('/data/violet/x29-runs/custody/longmem-dev-judge-v1')
def sha(x):return hashlib.sha256(x).hexdigest()
def c(x):return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def put(p,data):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(data);f.flush();os.fsync(f.fileno())
qabytes=QA.read_bytes();assert sha(qabytes)=='ecce9c4c79dc89d99534ac17b383a5cbb5b9f0c69ee98adaf0684742e3d95251';cal=CAL.read_bytes();assert sha(cal)=='bae87bc4ee755b6cfa5e81f8491b6862bdad37d52500475c0e6a3d709806294c'
tree=ast.parse(qabytes);func=[x for x in tree.body if isinstance(x,ast.FunctionDef) and x.name=='get_anscheck_prompt'];assert len(func)==1;ns={};exec(compile(ast.fix_missing_locations(ast.Module(body=func,type_ignores=[])),str(QA),'exec'),ns);prompt=ns['get_anscheck_prompt']
src=SRC.read_bytes();assert sha(src)=='d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442';byid={x['question_id']:x for x in json.loads(src)};keys=json.loads(Path('/data/violet/x29-runs/custody/longmem-v1/private.json').read_bytes());dev=keys['dev_ids'];assert len(dev)==6
responses=[json.loads(x) for x in raw.splitlines()];arms=('flat-off','flat-on','structured-off','structured-on','guarded-timestamp','hosted-luna');seen=set();items=[]
for x in responses:
 assert set(x)=={'root','arm','status','response'};root=x['root'];arm=x['arm'];assert root in [f'dev-{i:03}' for i in range(6)] and arm in arms and (root,arm) not in seen;seen.add((root,arm));assert arm!='hosted-luna' or root in ('dev-000','dev-001');assert x['status'] in ('ok','candidate_failure','infrastructure_failure');items.append(x)
assert all((f'dev-{i:03}',a) in seen for i in range(6) for a in arms[:5]);assert all((f'dev-{i:03}','hosted-luna') in seen for i in range(2));assert len(items)==32
norm=lambda s:' '.join(unicodedata.normalize('NFC',s).split());key=os.urandom(32);salts={x:os.urandom(32) for x in ('prompts','mapping','responses')}
def rank(d,x):return hmac.new(key,d.encode()+b'\0'+c(x),hashlib.sha256).hexdigest()
groups={};outcomes=[]
for x in items:
 i=int(x['root'][-3:]);ref=byid[dev[i]];v=x['response'];status=x['status'];out={'root':x['root'],'arm':x['arm'],'source_type':ref['question_type'],'abstention':ref['question_id'].endswith('_abs')}
 if status!='ok' or not isinstance(v,str) or not v.strip():out['determination']='candidate_failure' if status!='infrastructure_failure' else status;outcomes.append(out);continue
 if not out['abstention'] and ref['question_type']!='single-session-preference' and isinstance(ref['answer'],str) and norm(ref['answer']) and norm(v)==norm(ref['answer']):out['determination']='exact_positive';outcomes.append(out);continue
 identity=(x['root'],v);groups.setdefault(identity,{'question':ref['question'],'reference':ref['answer'],'response':v,'type':ref['question_type'],'abs':out['abstention'],'outcomes':[]})['outcomes'].append(out)
U=len(groups);assert U<=32
packets=[];mapping={}
def add(kind,ident,text,expected=None,duplicate_of=None):
 opaque=rank('packet-id',[kind,ident])[:24];assert opaque not in mapping;packets.append({'id':opaque,'prompt':text});mapping[opaque]={'kind':kind,'ident':ident,'expected':expected,'duplicate_of':duplicate_of}
for index,((root,response),g) in enumerate(sorted(groups.items(),key=lambda x:rank('group-order',[x[0][0],x[0][1]]))):
 ident=rank('group-id',[root,response])[:24];g['group_id']=ident;text=prompt(g['type'],g['question'],g['reference'],g['response'],abstention=g['abs']);add('study',ident,text)
for x in json.loads(cal):add('calibration',x['id'],prompt(x['type'],x['question'],x['reference'],x['response'],abstention=x['abs']),x['grade'])
for name in ('common-positive','abstention-negative'):
 x=next(v for v in json.loads(cal) if v['id']==name);add('calibration-duplicate',name,prompt(x['type'],x['question'],x['reference'],x['response'],abstention=x['abs']),x['grade'])
for g in sorted(groups.values(),key=lambda x:rank('study-duplicate',x['group_id']))[:math.ceil(U/4)]:add('study-duplicate',g['group_id'],prompt(g['type'],g['question'],g['reference'],g['response'],abstention=g['abs']),duplicate_of=g['group_id'])
packets.sort(key=lambda x:rank('dispatch-order',x['id']));assert len(packets)==12+U+math.ceil(U/4)<=52
for g in groups.values():
 for o in g['outcomes']:o['determination']='semantic';o['group_id']=g['group_id'];outcomes.append(o)
packetbytes=b'\n'.join(c(x) for x in packets)+b'\n';private=c({'key':key.hex(),'salts':{k:v.hex() for k,v in salts.items()},'mapping':mapping,'outcomes':outcomes,'source_response_sha256':sha(raw)})+b'\n';commit={'U':U,'calls':len(packets),'source_responses_sha256':sha(raw),'rubric_source_sha256':sha(qabytes),'calibration_source_sha256':sha(cal),'prompts_commitment':sha(b'prompts\0'+salts['prompts']+packetbytes),'mapping_commitment':sha(b'mapping\0'+salts['mapping']+private),'response_commitment':sha(b'responses\0'+salts['responses']+raw),'salt_hashes':{k:sha(v) for k,v in salts.items()},'scope':'six development roots only; semantic panel requires every calibration and duplicate to pass; no primary confirmation inference'}
os.umask(0o077);OUT.mkdir(mode=0o700);put(OUT/'packets.jsonl',packetbytes);put(OUT/'private.json',private);put(OUT/'commitment.json',c(commit)+b'\n');print(json.dumps({'U':U,'calls':len(packets),'packet_sha256':sha(packetbytes),'commitment_sha256':sha((OUT/'commitment.json').read_bytes())},sort_keys=True))
