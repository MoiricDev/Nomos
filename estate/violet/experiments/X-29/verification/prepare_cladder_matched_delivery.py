#!/usr/bin/env python3
"""Freeze a single matched CLadder delivery; do not publish the private map."""
import hashlib,hmac,json,os
from pathlib import Path
D=Path('/data/violet/x29-runs/custody/cladder-story-disjoint-v1'); O=D/'delivery-v1'
V=Path('/data/violet/x29-work/verify/experiments/X-29/verification/src/bin/h2-confirm-score.rs')
def b(x): return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x): return hashlib.sha256(x).hexdigest()
def put(p,data):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(data);f.flush();os.fsync(f.fileno())
matched=json.loads((D/'private.json').read_bytes())['matched'];commit=json.loads((D/'commitment.json').read_bytes());assert commit['questions']==len(matched)<=120
if commit['topologies']!=10 or commit['both_rungs']!=10:raise SystemExit('independent-rung roster unavailable; do not release as qualified')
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
commits={n:sha(b'violet-x29-delivery-v1\0'+n.encode()+b'\0'+salts[n]+v) for n,v in [('input',source),('order',orderbytes),('map',mapping)]};out={'source_selection_sha256':sha((D/'commitment.json').read_bytes()),'count':len(rows),'commitments':commits,'salt_hashes':{k:sha(v) for k,v in salts.items()},'scorer_source_sha256':sha(V.read_bytes()),'cohort_manifest_sha256':sha(manifest),'engine_source_commit':'efe767c4791ff46074d2269cdf71d5212a774786','engine_binary_sha256':'51fdf43e6cc2a8e235af80faea599fc75011a8d55e2ba305a4098c1bf34e8481','scope':'Source-label agreement; story-disjoint does not establish all generator independence. Inputs withheld until all candidate contracts frozen.'};put(O/'commitment.json',b(out)+b'\n');print(json.dumps({'n':len(rows),'commitment_sha256':sha((O/'commitment.json').read_bytes()),'cohorts_sha256':sha(manifest)},sort_keys=True))
