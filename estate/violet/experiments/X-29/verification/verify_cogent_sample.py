#!/usr/bin/env python3
"""Independently audit legal CoGenT payloads and keyed native witnesses."""
import copy,hashlib,hmac,importlib.util,json,zipfile
from collections import Counter,defaultdict
from pathlib import Path
B=Path('/data/violet/x29-runs');D=B/'custody/cogent-source-census-v1';key=(B/'custody/cogent-retired-v1/key').read_bytes();engine_path=B/'h1/grader-upstream/question_engine.py';assert hashlib.sha256(engine_path.read_bytes()).hexdigest()=='b4b4d4e38d5c57470271b095cb5087af41b234efc8fb6103d898724b9081b4c2';spec=importlib.util.spec_from_file_location('engine',engine_path);e=importlib.util.module_from_spec(spec);spec.loader.exec_module(e)
def sha(b):return hashlib.sha256(b).hexdigest()
def ans(program,scene):
 nodes=[{'type':x['function'],'inputs':x['inputs'],'side_inputs':x.get('value_inputs',[])} for x in program];v=e.answer_question({'nodes':nodes},None,copy.deepcopy(scene),cache_outputs=False)
 return None if v=='__INVALID__' else ('yes' if v else 'no') if type(v) is bool else str(v)
def priority(r):return hmac.digest(key,b'independent-audit\0'+r['id'].encode(),'sha256')
roster=json.loads((D/'private/answers-roots.json').read_bytes());legal=[json.loads(x) for x in (D/'legal/projection.jsonl').read_bytes().splitlines()];assert len(roster)==len(legal)==96;byid={x['id']:x for x in roster};assert len(byid)==len({x['id'] for x in legal})==96 and set(byid)=={x['id'] for x in legal};meta=zipfile.ZipFile(B/'h1/CLEVR_CoGenT_v1.0_no_images.zip');imgs=zipfile.ZipFile(B/'h1/CLEVR_CoGenT_v1.0.zip');scenes={};questions={}
for split in ('A','B'):
 scenes[split]={x['image_index']:x for x in json.loads(meta.read(f'CLEVR_CoGenT_v1.0/scenes/CLEVR_val{split}_scenes.json'))['scenes']};questions[split]={x['question_index']:x for x in json.loads(meta.read(f'CLEVR_CoGenT_v1.0/questions/CLEVR_val{split}_questions.json'))['questions']}
blocks=defaultdict(list);cats=Counter()
for x in legal:
 assert set(x)=={'id','question','image','image_sha256'} and x['image']==f"png/{x['id']}.png";r=byid[x['id']];q=r['case'];split=q['split'];native=questions[split][q['question']];assert x['question']==q['text']==native['question'] and q['answer']==native['answer'] and native['image_index']==q['image'];png=(D/'legal'/x['image']).read_bytes();official=imgs.read(f"CLEVR_CoGenT_v1.0/images/val{split}/{q['file']}");assert png==official and sha(png)==x['image_sha256']==r['image_sha256'];blocks[r['block']].append(r)
assert len(blocks)==32
for rows in blocks.values():
 assert len(rows)==3 and Counter(x['case']['split'] for x in rows)=={'A':1,'B':2};assert len({(x['case']['family'],x['case']['domain'],x['case']['skeleton']) for x in rows})==1;shapes={x['case']['focus']['shape'] for x in rows};assert len(shapes)==1;cats[next(iter(shapes))]+=1
assert cats=={'cube':12,'cylinder':12,'sphere':8}
for split in ('A','B'):
 for shape in ('cube','cylinder','sphere'):
  pool=[r for r in roster if r['case']['split']==split and r['case']['focus']['shape']==shape];r=min(pool,key=priority);c=r['case'];sc=scenes[split][c['image']];q=questions[split][c['question']];original=ans(q['program'],sc);assert original==c['answer'];focals=[];pal={'cube':('gray','blue','brown','yellow') if split=='A' else ('red','green','purple','cyan'),'cylinder':('red','green','purple','cyan') if split=='A' else ('gray','blue','brown','yellow')};allcolors=('gray','blue','brown','yellow','red','green','purple','cyan');all_edits={}
  for i,obj in enumerate(sc['objects']):
   colors=allcolors if obj['shape']=='sphere' else pal[obj['shape']];shapes=['sphere'] if obj['shape']!='sphere' else [v for v in ('cube','cylinder') if obj['color'] in pal[v]];changes={}
   for attr,vals in [('color',[v for v in colors if v!=obj['color']]),('shape',shapes)]:
    outcomes=[]
    for value in vals:
     edited=copy.deepcopy(sc);edited['objects'][i][attr]=value;outcomes.append((value,ans(q['program'],edited)))
    changes[attr]=outcomes
   all_edits[i]=changes
   if all(any(v is not None and v!=original for _,v in changes[attr]) for attr in ('color','shape')):focals.append(i)
  assert focals==[c['focus']['index']]
  for attr in ('color','shape'):
   w=c['focus'][attr+'_witness'];assert (w['value'],w['answer']) in all_edits[focals[0]][attr] and w['answer']!=original
  if shape=='sphere':
   for i,obj in enumerate(sc['objects']):
    if obj['shape']!='sphere':assert all(value==original for variants in all_edits[i].values() for _,value in variants)
print(json.dumps({'payload_rows':96,'original_png_and_question_matches':96,'official_question_image_binding':96,'blocks':dict(cats),'keyed_strata_witness_checks':6,'scope':'six independent native-engine witness recomputations; unknown source-generator lineage and competence remain unqualified'},sort_keys=True))
