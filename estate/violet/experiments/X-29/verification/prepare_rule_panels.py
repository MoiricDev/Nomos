#!/usr/bin/env python3
"""Seal source-native ARC and COGS roots; do not expose test inputs or keys."""
import collections,hashlib,hmac,json,os
from pathlib import Path
P=Path('/data/violet/x29-runs/h1'); OUT=Path('/data/violet/x29-runs/custody/rules-v1')
def canon(x):return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def rank(k,d,x):return hmac.new(k,d.encode()+b'\0'+canon(x),hashlib.sha256).digest()
def save(path,b):
 fd=os.open(path,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(b);f.flush();os.fsync(f.fileno())
os.umask(0o077);OUT.mkdir(mode=0o700)
key=os.urandom(32);salts={}; commitments={}; selected={}
arc=P/'ConceptARC'; corpus=arc/'corpus';dev={(P/x).resolve() for x in (P/'arc-development-roots.txt').read_text().splitlines()}; groups=sorted(x for x in corpus.iterdir() if x.is_dir());
if len(groups)!=16 or len(dev)!=16:raise SystemExit('unexpected ARC inventory')
dev_hashes={sha(x.read_bytes()) for x in dev}
a=[];ar=[]
for group in groups:
 files=sorted((x for x in group.glob('*.json') if x.resolve() not in dev and sha(x.read_bytes()) not in dev_hashes),key=lambda x:rank(key,'arc:'+group.name,x.name))
 if len(files)<3:raise SystemExit('insufficient ARC distinct roots')
 for arr,fs in ((a,files[:2]),(ar,files[2:3])):
  for f in fs:
   data=json.loads(f.read_bytes()); arr.append({'family':group.name,'root':str(f.relative_to(arc)), 'evidence':{'train':data['train'],'test':[x['input'] for x in data['test']]}, 'gold':[x['output'] for x in data['test']]})
selected['conceptarc_confirmation']=a;selected['conceptarc_repair']=ar
cogs=P/'COGS/data';gen=(cogs/'gen.tsv').read_bytes();
if sha(gen)!='d013d9eee0bafc153f8decc85f42814ac97260f84964d980e1e2b84577b82361':raise SystemExit('COGS hash mismatch')
devsent={line.split('\t')[0] for line in (cogs/'dev.tsv').read_text().splitlines()};cats=collections.defaultdict(list)
for i,line in enumerate(gen.decode().splitlines()):
 fields=line.split('\t');
 if len(fields)!=3:raise SystemExit('invalid COGS row')
 sentence,answer,category=fields
 if sentence not in devsent: cats[category].append({'root':i,'sentence':sentence,'gold':answer,'category':category})
if len(cats)!=21:raise SystemExit('unexpected category count')
conf=[];repair=[];used=set()
for category,items in sorted(cats.items()):
 items.sort(key=lambda x:rank(key,'cogs:'+category,x['root'])); uniq=[]
 for item in items:
  if item['sentence'] not in used:
   used.add(item['sentence']);uniq.append(item)
  if len(uniq)==5:break
 if len(uniq)<5:raise SystemExit('insufficient distinct COGS roots')
 conf+=uniq[:4];repair+=uniq[4:5]
selected['cogs_confirmation']=conf;selected['cogs_repair']=repair
for name,items in selected.items():
 for field,obj in [('roots',[x['root'] for x in items]),('inputs',[x.get('evidence',x.get('sentence')) for x in items]),('answers',[x['gold'] for x in items])]:
  label=name+'_'+field;salt=os.urandom(32);salts[label]=salt.hex();commitments[label]={'commitment':sha(b'violet-x29-rule-v1\0'+label.encode()+b'\0'+salt+canon(obj)),'salt_hash':sha(salt)}
private={'key':key.hex(),'salts':salts,'panels':selected};save(OUT/'private.json',canon(private)+b'\n')
public={'source':'X-28 source-pins','counts':{k:len(v) for k,v in selected.items()},'commitments':commitments,'scope':'Task IDs and exact COGS development sentences are excluded; concept and grammar category families recur. Independent-family inference and broader pretraining exposure remain open.'};save(OUT/'commitment.json',canon(public)+b'\n');print(json.dumps({'counts':public['counts'],'commitment_sha256':sha((OUT/'commitment.json').read_bytes())},sort_keys=True))
