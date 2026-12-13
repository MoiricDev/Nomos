#!/usr/bin/env python3
"""Reserve a second public-development screen without touching sealed roots."""
import hashlib,hmac,json,os
from pathlib import Path
P=Path('/data/violet/x29-runs/h1');C=Path('/data/violet/x29-runs/custody/rules-v1/private.json');O=Path('/data/violet/x29-runs/custody/rule-dev2-v1');PUBLIC=P/'dev-v2'
def b(x):return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def write(p,x):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(x);f.flush();os.fsync(f.fileno())
private=json.loads(C.read_bytes());panels=private['panels'];arc=P/'ConceptARC';dev={(P/x).resolve() for x in (P/'arc-development-roots.txt').read_text().splitlines()};reserved={(arc/x['root']).resolve() for n in ('conceptarc_confirmation','conceptarc_repair') for x in panels[n]};used={sha(x.read_bytes()) for x in dev|reserved};key=os.urandom(32)
def tag(d,x):return hmac.new(key,d.encode()+b'\0'+b(x),hashlib.sha256).hexdigest()[:24]
records=[];missing=[]
for group in sorted((arc/'corpus').iterdir()):
 if not group.is_dir():continue
 avail=[f for f in sorted(group.glob('*.json')) if f.resolve() not in dev|reserved and sha(f.read_bytes()) not in used]
 if not avail:missing.append(group.name);continue
 f=avail[0];used.add(sha(f.read_bytes()));v=json.loads(f.read_bytes());records.append({'dataset':'conceptarc','root':str(f.relative_to(arc)),'group':group.name,'evidence':{'train':v['train'],'test':[x['input'] for x in v['test']]},'gold':[x['output'] for x in v['test']]})
lines=(P/'COGS/data/dev.tsv').read_text().splitlines();assert len(lines)>=168
rows=[line.split('\t') for line in lines];assert all(len(x)==3 for x in rows)
norm=lambda s:' '.join(s.split())
prior={norm(x[0]) for x in rows[:84]};part=rows[84:168];assert len(part)==84 and len({norm(x[0]) for x in part})==84 and not prior&{norm(x[0]) for x in part},'COGS dev overlap'
for i,(sentence,gold,category) in enumerate(part,84):records.append({'dataset':'cogs','root':i,'group':category,'evidence':{'sentence':sentence},'gold':gold})
arms=('flat_off','flat_on','structured_off','structured_on','general_control');requests=[];keys=[]
for x in records:
 identity=[x['dataset'],x['root']];rid=tag('root',identity);keys.append({'id':rid,'dataset':x['dataset'],'gold':x['gold'],'root':x['root'],'group':x['group']})
 for arm in arms:
  evidence=x['evidence']
  if arm.startswith('structured'):
   if x['dataset']=='cogs':evidence={'tokens':evidence['sentence'].split()}
   else:evidence={'demonstrations':[{'input':{'rows':d['input']},'output':{'rows':d['output']}} for d in evidence['train']],'queries':[{'rows':t} for t in evidence['test']]}
  requests.append({'id':rid,'case':{'dataset':x['dataset'],'arm':arm,'evidence':evidence}})
requests.sort(key=lambda x:tag('order',[x['id'],x['case']['arm']]));public=b'\n'.join(b(x) for x in requests)+b'\n';secret=b'\n'.join(b(x) for x in keys)+b'\n';salt=os.urandom(32)
os.umask(0o077);O.mkdir(mode=0o700);PUBLIC.mkdir(mode=0o700);write(O/'keys.jsonl',secret);write(O/'key',key);write(O/'salt',salt);write(PUBLIC/'requests.jsonl',public)
commit={'requests_sha256':sha(public),'keys_commitment':sha(b'x29-dev2\0'+salt+secret),'salt_sha256':sha(salt),'counts':{'conceptarc':len(records)-84,'cogs':84,'arms':5,'requests':len(requests)},'unavailable_arc_concepts':missing,'scope':'New exact source roots and normalized COGS sentences; concept and grammar generator families still recur. Dev2 remains development, not confirmation.'};write(PUBLIC/'manifest.json',b(commit)+b'\n');print(json.dumps({'manifest_sha256':sha((PUBLIC/'manifest.json').read_bytes()),**commit},sort_keys=True))
