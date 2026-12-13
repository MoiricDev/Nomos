#!/usr/bin/env python3
"""One pre-outcome max-coverage story/topology match; never inspect labels in selection."""
import collections,hashlib,hmac,json,os
from pathlib import Path
SRC=Path('/data/violet/x29-runs/h2/source');OLD=Path('/data/violet/x29-runs/custody/cladder-v1-attempt2');OUT=Path('/data/violet/x29-runs/custody/cladder-story-disjoint-v1')
def canon(x):return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def rank(k,dom,x):return hmac.new(k,dom.encode()+b'\0'+canon(x),hashlib.sha256).hexdigest()
def put(p,b):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(b);f.flush();os.fsync(f.fileno())
os.umask(0o077); qraw=(SRC/'cladder-v1-q-balanced.json').read_bytes();mraw=(SRC/'cladder-v1-meta-models.json').read_bytes()
if sha(qraw)!='7ca1e3c0aa3d0e3ab7f0a31d469c9a7ce738526c7a78b2e5649d17670c27b699' or sha(mraw)!='f288ed9046a1ef5e39c0dbf6b971b8a3a485887130b7831dc5da4fe2af5d64b5':raise SystemExit('source hash mismatch')
old=json.loads((OLD/'private.json').read_bytes());excluded=set(old['partitions']['development'])|set(old['partitions']['repair']);key=Path('/data/violet/x29-runs/custody/cladder-match-v1.key').read_bytes();assert sha(key)=='2900e653d09cbcbb182965ee42e01319235d92e5030c3eb2c77c8e5c3ac8b6a0';qs=json.loads(qraw);models={m['model_id']:m for m in json.loads(mraw)}
# The public README worked example 16825 is not in the balanced archive.
# Exact public question and Given Info match identify college_wage (IV, model 435).
if not any(x['meta']['story_id']=='college_wage' for x in qs):raise SystemExit('worked-example story missing')
excluded.add('college_wage');excluded.add('nonsense0')
by_model=collections.defaultdict(list)
for q in qs:
 m=q['meta'];
 if m['story_id'] not in excluded:by_model[(m['graph_id'],m['story_id'],m['model_id'])].append(q)
graphs=sorted({g for g,s,m in by_model});stories=sorted({s for g,s,m in by_model},key=lambda s:rank(key,'story',s));assert len(graphs)==10
edge_models=collections.defaultdict(list)
for (g,s,m),items in by_model.items():
 r={str(x['meta']['rung']) for x in items};edge_models[(g,s)].append((m,r))
# Each edge carries coverage if <=4 models can jointly cover both primary rungs.
def choose(g,s):
 ms=edge_models[(g,s)];ordered=sorted(ms,key=lambda v:(-len(v[1]&{'2','3'}),rank(key,'model:'+g+':'+s,v[0])));picked=[];covered=set()
 for need in ('2','3'):
  if need not in covered:
   found=next((x for x in ordered if need in x[1] and x not in picked),None)
   if found:picked.append(found);covered|=found[1]
 for x in ordered:
  if len(picked)==4:break
  if x not in picked:picked.append(x);covered|=x[1]
 return picked,covered
edges={(g,s):choose(g,s) for g,s in edge_models};dp={0:(0,[])}
# Fixed maximum-weight matching by DP over topology subsets. Score 101 for both primary rungs, 1 for other covered topology.
for story in stories:
 nxt=dict(dp)
 for mask,(score,path) in dp.items():
  for i,g in enumerate(graphs):
   if mask>>i&1 or (g,story) not in edges:continue
   _,covered=edges[(g,story)];w=101 if {'2','3'}<=covered else 1;newmask=mask|(1<<i);cand=(score+w,path+[(g,story)])
   prev=nxt.get(newmask)
   if prev is None or cand[0]>prev[0]:nxt[newmask]=cand
 dp=nxt
score,path=max(dp.values(),key=lambda v:(v[0],len(v[1])));matched=[]
for g,s in sorted(path):
 for mid,available in edges[(g,s)][0]:
  items=by_model[(g,s,mid)]
  for rung in ('1','2','3'):
   r=[x for x in items if str(x['meta']['rung'])==rung]
   if r:
    q=min(r,key=lambda x:rank(key,'question:'+g,x['question_id']));matched.append({'graph_id':g,'story_id':s,'model_id':mid,'question_id':q['question_id'],'rung':rung,'background':models[mid]['background'],'given_info':q['given_info'],'question':q['question'],'answer':q['answer']})
matched.sort(key=lambda x:rank(key,'order',x['question_id']));covered_both=sum(1 for g,s in path if {'2','3'}<=edges[(g,s)][1]);OUT.mkdir(mode=0o700);salts={x:os.urandom(32) for x in ['roots','inputs','answers']};private={'key':key.hex(),'salts':{k:v.hex() for k,v in salts.items()},'matched':matched,'story_assignment':path};put(OUT/'private.json',canon(private)+b'\n');objects={'roots':[(x['graph_id'],x['story_id'],x['model_id']) for x in matched],'inputs':[{k:x[k] for k in ('background','given_info','question')} for x in matched],'answers':[x['answer'] for x in matched]};commits={k:sha(b'violet-x29-h2-story-match-v1\0'+k.encode()+b'\0'+salts[k]+canon(v)) for k,v in objects.items()};pub={'prior_selection_sha256':sha((OLD/'commitment.json').read_bytes()),'source_sha256':{'questions':sha(qraw),'models':sha(mraw)},'algorithm':'single max-weight bipartite DP, score 101 for both higher rungs and 1 for any other topology; deterministic HMAC iteration breaks ties','topologies':len(path),'both_rungs':covered_both,'questions':len(matched),'commitments':commits,'salt_hashes':{k:sha(v) for k,v in salts.items()},'scope':'Distinct story IDs across topology assignments eliminate this dependency only; topology and generator independence remain assumptions. Scorer, input projection and arm order are not yet frozen.'};put(OUT/'commitment.json',canon(pub)+b'\n');print(json.dumps({'topologies':len(path),'both_rungs':covered_both,'questions':len(matched),'commitment_sha256':sha((OUT/'commitment.json').read_bytes())},sort_keys=True))
