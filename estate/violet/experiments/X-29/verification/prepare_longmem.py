#!/usr/bin/env python3
import collections,hashlib,hmac,json,os
from pathlib import Path
SRC=Path('/data/violet/x29-runs/h3/source/longmemeval_s_cleaned.json'); D=Path('/data/violet/x29-runs/custody/longmem-v1'); DEV=Path('/data/violet/x29-runs/h3/source/longmem-development.jsonl')
def canon(x):return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def rank(k,dom,x):return hmac.new(k,dom.encode()+b'\0'+canon(x),hashlib.sha256).digest()
def put(p,b):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(b);f.flush();os.fsync(f.fileno())
os.umask(0o077); raw=SRC.read_bytes();expect='d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442'
if sha(raw)!=expect:raise SystemExit('source digest mismatch')
data=json.loads(raw);key=os.urandom(32);groups=collections.defaultdict(list);abst=[]
for x in data:
 (abst if x['question_id'].endswith('_abs') else groups[x['question_type']]).append(x)
if len(data)!=500 or len(abst)!=30 or len(groups)!=6:raise SystemExit('source shape mismatch')
def visible(x):
 return {'question':x['question'],'question_date':x['question_date'],'haystack_dates':x['haystack_dates'],'haystack_sessions':[[{'role':t['role'],'content':t['content']} for t in sess] for sess in x['haystack_sessions']]}
confirmation=list(abst)
for ty,rows in sorted(groups.items()):confirmation+=sorted(rows,key=lambda x:rank(key,'confirm:'+ty,x['question_id']))[:5]
if len(confirmation)!=60:raise SystemExit('selection size mismatch')
confirmids={x['question_id'] for x in confirmation};sessions={s for x in confirmation for s in x['haystack_session_ids']}
# Development histories must have no exact source session ID in the confirmation set.
dev=[]
for ty,rows in sorted(groups.items()):
 eligible=[x for x in rows if x['question_id'] not in confirmids and not sessions.intersection(x['haystack_session_ids'])]
 if not eligible:raise SystemExit('no session-disjoint development root for type')
 dev.append(min(eligible,key=lambda x:rank(key,'dev:'+ty,x['question_id'])))
# Connected components of shared session IDs are inference roots, not question counts.
parent=list(range(len(confirmation)))
def find(x):
 while parent[x]!=x:parent[x]=parent[parent[x]];x=parent[x]
 return x
seen={}
for i,x in enumerate(confirmation):
 for s in x['haystack_session_ids']:
  if s in seen:parent[find(i)]=find(seen[s])
  else:seen[s]=i
components=len({find(i) for i in range(len(confirmation))})
D.mkdir(mode=0o700);salts={k:os.urandom(32) for k in ('roots','inputs','answers')}; roots=[x['question_id'] for x in confirmation]; inputs=[visible(x) for x in confirmation];answers=[x['answer'] for x in confirmation]
private={'key':key.hex(),'salts':{k:v.hex() for k,v in salts.items()},'confirmation_ids':roots,'dev_ids':[x['question_id'] for x in dev],'components':[find(i) for i in range(len(confirmation))]};put(D/'private.json',canon(private)+b'\n')
commitments={k:sha(b'violet-x29-longmem-v1\0'+k.encode()+b'\0'+salts[k]+canon(v)) for k,v in [('roots',roots),('inputs',inputs),('answers',answers)]}
pub={'source_sha256':sha(raw),'counts':{'confirmation':60,'unanswerable':30,'answerable':30,'development':len(dev),'session_connected_components':components},'commitments':commitments,'salt_hashes':{k:sha(v) for k,v in salts.items()},'scope':'Selection and hash commitments only; no scored outcomes. Shared-session components do not prove independent source histories.'};put(D/'commitment.json',canon(pub)+b'\n')
# Gold answers, locations, native IDs and absence labels stay in custody.
items=[]
for i,x in enumerate(dev):
 items.append(canon({'id':f'dev-{i:03d}',**visible(x)}))
put(DEV,b'\n'.join(items)+b'\n');print(json.dumps({'counts':pub['counts'],'commitment_sha256':sha((D/'commitment.json').read_bytes()),'dev_projection_sha256':sha(DEV.read_bytes())},sort_keys=True))
