#!/usr/bin/env python3
import hashlib,hmac,json,os
from pathlib import Path
P=Path('/data/violet/x29-runs/h3/source/scienceworld-inventory.json'); D=Path('/data/violet/x29-runs/custody/scienceworld-v1')
def canon(x):return json.dumps(x,sort_keys=True,separators=(',',':')).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def rank(key,domain,x):return hmac.new(key,domain.encode()+b'\0'+canon(x),hashlib.sha256).digest()
def put(p,b):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(b);f.flush();os.fsync(f.fileno())
os.umask(0o077);raw=P.read_bytes()
if sha(raw)!='97bc1c1a590189c6101395cfe86773cdf4a5064fcf11e704b91a21a794257f33':raise SystemExit('inventory hash mismatch')
inventory=json.loads(raw);tasks=inventory['tasks'];assert len(tasks)==30 and len({x['task'] for x in tasks})==30
key=os.urandom(32);panel=[];repair=[]
for row in tasks:
 train,dev,test=map(set,(row['train'],row['dev'],row['test']))
 if train & dev or train & test or dev & test:raise SystemExit('source variation split overlaps')
 ordered=sorted(test,key=lambda x:rank(key,row['task'],x))
 if len(ordered)<3:raise SystemExit('fewer than three test variations')
 panel += [{'task':row['task'],'variation':x} for x in ordered[:2]]
 repair += [{'task':row['task'],'variation':ordered[2]}]
assert {'task':'boil','variation':14} not in panel and {'task':'find-plant','variation':150} not in panel
D.mkdir(mode=0o700);salt=os.urandom(32);obj={'confirmation':panel,'repair':repair,'key':key.hex(),'salt':salt.hex()};put(D/'private.json',canon(obj)+b'\n');pub={'source_sha256':sha(raw),'jar_sha256':inventory['jar_sha256'],'counts':{'confirmation':len(panel),'repair':len(repair)},'roots_commitment':sha(b'violet-x29-scienceworld-v1\0'+salt+canon({'confirmation':panel,'repair':repair})),'salt_hash':sha(salt),'scope':'Test variations disjoint from train/dev IDs; templates recur across partitions and prior model exposure remains unknown.'};put(D/'commitment.json',canon(pub)+b'\n');print(json.dumps({'counts':pub['counts'],'commitment_sha256':sha((D/'commitment.json').read_bytes())},sort_keys=True))
