#!/usr/bin/env python3
"""Freeze a single matched CLadder delivery; do not publish the private map."""
import hashlib,hmac,json,os
from pathlib import Path
D=Path('/data/violet/x29-runs/custody/cladder-story-disjoint-v1'); O=D/'descriptive-delivery-v1'
V=Path('/data/violet/x29-work/verify/experiments/X-29/verification/src/bin/h2-confirm-score.rs')
def b(x): return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x): return hashlib.sha256(x).hexdigest()
def put(p,data):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(data);f.flush();os.fsync(f.fileno())
matched=json.loads((D/'private.json').read_bytes())['matched'];commit=json.loads((D/'commitment.json').read_bytes());assert commit['questions']==len(matched)<=120
if commit['topologies']!=10 or commit['both_rungs']!=9 or commit['questions']!=87:raise SystemExit('unexpected descriptive roster; stop')
key=os.urandom(32);salts={x:os.urandom(32) for x in ['input','order','map']}
def opaque(domain,obj):return hmac.new(key,domain.encode()+b'\0'+b(obj),hashlib.sha256).hexdigest()[:24]
rows=[];truth={};groups={};cohorts={'h2.rung2':[],'h2.rung3':[]}
for q in matched:
 idx=opaque('question',[q['graph_id'],q['story_id'],q['model_id'],q['rung'],q['question_id']]);root=opaque('root',[q['graph_id'],q['story_id'],q['model_id']]);cluster=opaque('topology',q['graph_id']);assert idx not in truth
 rows.append({'id':idx,**{k:q[k] for k in ('background','given_info','question')}});truth[idx]={'answer':q['answer'],'rung':str(q['rung']),'opaque_root':root,'opaque_topology':cluster};groups.setdefault((cluster,str(q['rung'])),[]).append(idx)
 if str(q['rung']) in ('2','3'):cohorts['h2.rung'+str(q['rung'])].append({'id':root,'cluster':cluster,'max':1})
order={}
for g,ids in sorted(groups.items()):
 ids.sort(key=lambda x:opaque('order:'+':'.join(g),x));start=int(opaque('parity',g),16)%2
 for i,idx in enumerate(ids):order[idx]='causal' if (i+start)%2==0 else 'association'
source=b'\n'.join(b(x) for x in rows)+b'\n';orderbytes=b(order)+b'\n';mapping=b({'truth':truth,'key':key.hex(),'salts':{k:v.hex() for k,v in salts.items()}})+b'\n';manifest=b({'cohorts':cohorts})+b'\n'
os.umask(0o077);O.mkdir(mode=0o700)
for n,v in [('input.jsonl',source),('order.json',orderbytes),('private-map.json',mapping),('cohorts.json',manifest)]:put(O/n,v)
commits={n:sha(b'violet-x29-delivery-v1\0'+n.encode()+b'\0'+salts[n]+v) for n,v in [('input',source),('order',orderbytes),('map',mapping)]};out={'source_selection_sha256':sha((D/'commitment.json').read_bytes()),'count':len(rows),'commitments':commits,'salt_hashes':{k:sha(v) for k,v in salts.items()},'scorer_source_sha256':sha(V.read_bytes()),'direct_scorer_source_sha256':sha((V.parent/'h2-direct-confirm-score.rs').read_bytes()),'cohort_manifest_sha256':sha(manifest),'direct_model':{'checkpoint_revision':'989aa7980e4cf806f80c7fef2b1adb7bc71aa306','weights_sha256':'dd924a11b4c220f385b51ffa522daea7c9f3d850e31b162bb5661df483c6d3ee','tokenizer_sha256':'c0382117ea329cdf097041132f6d735924b697924d6f6fc3945713e96ce87539','tokenizer_config_sha256':'5b5d4f65d0acd3b2d56a35b56d374a36cbc1c8fa5cf3b3febbbfabf22f359583','chat_template_sha256':'cd8e9439f0570856fd70470bf8889ebd8b5d1107207f67a5efb46e342330527f','prompt_header_sha256':'47c2215806cd0ef7382dd57422f6e1c49596e0d253990c7c53ea684b6e6ac2c9','source_revision':'0cd28e4b71fedbed6a89e6bb3d80836d92554b49','runner_sha256':'58860f191dc555ce0a272c4fb9b0e0024de1521bf86c5aa29dae29f7a1b07ebe','bridge_sha256':'3f8969e69feb226c5b8a554cc9c93208875029908d976b7c43e7c8bc293d3743','decision':'FP32 one-forward bare No=2753 vs Yes=9454; No on tie; no truncation'},'engine_source_commit':'efe767c4791ff46074d2269cdf71d5212a774786','engine_binary_sha256':'51fdf43e6cc2a8e235af80faea599fc75011a8d55e2ba305a4098c1bf34e8481','scope':'Prospectively authorized descriptive-only 87-row source-label agreement; only 9/10 topologies cover both higher rungs; registered inference unavailable. Inputs withheld until candidate contracts frozen.'};put(O/'commitment.json',b(out)+b'\n');print(json.dumps({'n':len(rows),'commitment_sha256':sha((O/'commitment.json').read_bytes()),'cohorts_sha256':sha(manifest)},sort_keys=True))
