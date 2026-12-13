#!/usr/bin/env python3
import collections,hashlib,hmac,json,os,zipfile
from pathlib import Path
P=Path('/data/violet/x29-runs/h1/CLEVR_CoGenT_v1.0_no_images.zip');D=Path('/data/violet/x29-runs/custody/cogent-v1')
def canon(x):return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def rank(k,domain,x):return hmac.new(k,domain.encode()+b'\0'+canon(x),hashlib.sha256).digest()
def put(p,b):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(b);f.flush();os.fsync(f.fileno())
os.umask(0o077); expected='1b3a7de7624e4204cea9eb91c9125ebcebea8e92a9088606f6114ab39cedb9e5'
if sha(P.read_bytes())!=expected:raise SystemExit('metadata archive hash mismatch')
key=os.urandom(32);panels={}
with zipfile.ZipFile(P) as z:
 for split,number in [('A',32),('B',64)]:
  prefix='CLEVR_CoGenT_v1.0/'
  qs=json.loads(z.read(prefix+f'questions/CLEVR_val{split}_questions.json'))['questions']
  scenes=json.loads(z.read(prefix+f'scenes/CLEVR_val{split}_scenes.json'))['scenes']
  byidx=collections.defaultdict(list)
  for q in qs:byidx[q['image_index']].append(q)
  scene={x['image_index']:x for x in scenes}; ids=sorted((i for i in byidx if i>=8 and i in scene),key=lambda i:rank(key,'val'+split,i))
  if len(ids)<number+1:raise SystemExit('insufficient scenes')
  def record(i):
   q=min(byidx[i],key=lambda v:v['question_index']);s=scene[i]
   return {'split':split,'image_index':i,'question_index':q['question_index'],'image_filename':q['image_filename'],'question':q['question'],'gold':q['answer'],'scene':s,'program':q['program']}
  panels['val'+split+'_confirmation']=[record(i) for i in ids[:number]]
  panels['val'+split+'_repair']=[record(i) for i in ids[number:number+1]]
D.mkdir(mode=0o700);salts={};commitments={}
for name,records in panels.items():
 for field,obj in [('roots',[(x['image_index'],x['question_index']) for x in records]),('inputs',[(x['image_filename'],x['question']) for x in records]),('answers',[x['gold'] for x in records])]:
  lab=name+'_'+field;salt=os.urandom(32);salts[lab]=salt.hex();commitments[lab]={'commitment':sha(b'violet-x29-cogent-v1\0'+lab.encode()+b'\0'+salt+canon(obj)),'salt_hash':sha(salt)}
private={'key':key.hex(),'salts':salts,'panels':panels};put(D/'private.json',canon(private)+b'\n');pub={'metadata_sha256':expected,'image_archive_sha256':'f4aae453dceb4a190948948c45173d7f7c328fcd4e19c83297e08823164b90c3','counts':{k:len(v) for k,v in panels.items()},'commitments':commitments,'scope':'Selected scene IDs exclude 0–7 in each validation condition. Distinct roots do not establish independent question templates; image bytes, scorer and arm order remain to be checked.'};put(D/'commitment.json',canon(pub)+b'\n');print(json.dumps({'counts':pub['counts'],'commitment_sha256':sha((D/'commitment.json').read_bytes())},sort_keys=True))
