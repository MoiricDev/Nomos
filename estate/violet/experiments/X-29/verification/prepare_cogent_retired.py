#!/usr/bin/env python3
"""Freeze pre-outcome retired CoGenT roots/templates and a private selection key."""
import hashlib,importlib.util,json,os,zipfile
from pathlib import Path
M=Path('/data/violet/x29-runs/h1/CLEVR_CoGenT_v1.0_no_images.zip');S=Path('/data/violet/x29-work/qualifier/experiments/X-29/cogent-grader/selector.py');E=Path('/data/violet/x29-runs/h1/grader-upstream/question_engine.py');D=Path('/data/violet/x29-runs/custody/cogent-retired-v1')
def sha(x):return hashlib.sha256(x).hexdigest()
def put(p,b):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(b);f.flush();os.fsync(f.fileno())
assert sha(M.read_bytes())=='1b3a7de7624e4204cea9eb91c9125ebcebea8e92a9088606f6114ab39cedb9e5';assert sha(E.read_bytes())=='b4b4d4e38d5c57470271b095cb5087af41b234efc8fb6103d898724b9081b4c2'
spec=importlib.util.spec_from_file_location('selector',S);mod=importlib.util.module_from_spec(spec);import sys;sys.modules['selector']=mod;spec.loader.exec_module(mod);engine=mod.engine_from(E);z=zipfile.ZipFile(M);families=set();skeletons=set()
for split in ('A','B'):
 q=json.loads(z.read(f'CLEVR_CoGenT_v1.0/questions/CLEVR_val{split}_questions.json'))['questions'];chosen={}
 for x in q:
  i=x['image_index']
  if i<8 and (i not in chosen or x['question_index']<chosen[i]['question_index']):chosen[i]=x
 assert len(chosen)==8
 for x in chosen.values():
  families.add(x['question_family_index']);_,dag,_=mod.plan(x['program'],engine);skeletons.add(mod.sha(mod.canon(dag)))
# Candidate-blind fixed preview; actual bounded stage must match before pair calls.
preview=Path('/data/violet/x29-runs/visual-control/crossed-retirement-preview.json').read_bytes();assert sha(preview)=='54daa8fe4e6cc494292d487e53b7e234a9f15ca9194047a61b76643262d704a5'
for pair in json.loads(preview)['pairs']:
 families.add(pair['source_family']);skeletons.add(pair['skeleton_sha256'])
# Synthetic count-present/count-absent dev variants expose this native operation skeleton.
skeletons.add(mod.sha(mod.canon([['scene',[]],['filter_color',[0]],['count',[1]]])))
retired={'images':{'A':list(range(32)),'B':list(range(8))},'question_families':sorted(families),'skeleton_sha256':sorted(skeletons),'parent_by_image':{},'retired_parents':[]};key=os.urandom(32);encoded=json.dumps(retired,sort_keys=True,separators=(',',':')).encode()+b'\n';os.umask(0o077);D.mkdir(mode=0o700);put(D/'retired.json',encoded);put(D/'key',key);print(json.dumps({'retired_sha256':sha(encoded),'key_commitment':sha(key),'preview_sha256':sha(preview),'retired_images':40,'exposed_families':len(families),'exposed_skeletons':len(skeletons),'scope':'native minimum-question dev templates and fixed A bank retired; synthetic count skeleton retired; upstream generation lineage remains unqualified'},sort_keys=True))
