#!/usr/bin/env python3
"""Smoke-test pinned grader engine on hand cases and eight public dev scenes."""
import copy,hashlib,importlib.util,json,zipfile
from pathlib import Path
P=Path('/data/violet/x29-runs/h1/grader-upstream/question_engine.py'); assert hashlib.sha256(P.read_bytes()).hexdigest()=='b4b4d4e38d5c57470271b095cb5087af41b234efc8fb6103d898724b9081b4c2'
spec=importlib.util.spec_from_file_location('official_clevr_engine',P); engine=importlib.util.module_from_spec(spec);spec.loader.exec_module(engine)
def evaluate(program,scene):
 s=copy.deepcopy(scene)
 for k in list(s):
  if k.startswith('_same_'):del s[k]
 nodes=[{'type':n['function'],'inputs':n['inputs'],'side_inputs':n.get('value_inputs',[])} for n in program]
 return engine.answer_question({'nodes':nodes},None,s,cache_outputs=False)
def item(f,inputs,values=()):return {'function':f,'inputs':list(inputs),'value_inputs':list(values)}
s={'objects':[{'shape':'cube','color':'red'},{'shape':'sphere','color':'red'}],'relationships':{}}
p=[item('scene',[]),item('filter_shape',[0],['cube']),item('unique',[1]),item('same_color',[2]),item('count',[3])]
assert evaluate(p,s)==1
s['objects'][1]['color']='blue';assert evaluate(p,s)==0
s['objects'][1]['shape']='cube';assert evaluate(p,s)=='__INVALID__'
z=zipfile.ZipFile('/data/violet/x29-runs/h1/CLEVR_CoGenT_v1.0_no_images.zip');checks={}
for split in ('valA','valB'):
 def load(part):
  name=next(n for n in z.namelist() if n.endswith('/'+part+'/CLEVR_'+split+'_'+part+'.json'));return json.loads(z.read(name))[part]
 scenes={x['image_index']:x for x in load('scenes') if x['image_index']<8};qs=load('questions');chosen={}
 for q in qs:
  i=q['image_index']
  if i<8 and (i not in chosen or q['question_index']<chosen[i]['question_index']):chosen[i]=q
 assert len(scenes)==len(chosen)==8
 def official(x):return ('yes' if x else 'no') if isinstance(x,bool) else str(x)
 assert all(official(evaluate(q['program'],scenes[i]))==q['answer'] for i,q in chosen.items())
 checks[split]=len(chosen)
print(json.dumps({'engine_sha256':hashlib.sha256(P.read_bytes()).hexdigest(),'manual_cases':['same-color before and after edit','ambiguous unique rejected'],'development_original_answer_agreement':checks,'scope':'hand examples and 16 public dev scenes only; not a relevance predicate or confirmation roster'},sort_keys=True))
