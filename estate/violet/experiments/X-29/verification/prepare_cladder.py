#!/usr/bin/env python3
"""Seal a CLadder selection and publish only a development input projection."""
import collections, hashlib, hmac, json, os
from pathlib import Path

SOURCE = Path('/data/violet/x29-runs/h2/source')
BASE = Path('/data/violet/x29-runs/custody')
DEV = Path('/data/violet/x29-runs/h2/development-input.jsonl')
EXPECTED = {'cladder-v1-q-balanced.json': '7ca1e3c0aa3d0e3ab7f0a31d469c9a7ce738526c7a78b2e5649d17670c27b699', 'cladder-v1-meta-models.json': 'f288ed9046a1ef5e39c0dbf6b971b8a3a485887130b7831dc5da4fe2af5d64b5'}

def canon(x):
    return json.dumps(x, sort_keys=True, separators=(',', ':'), ensure_ascii=False).encode()
def digest(x): return hashlib.sha256(x).hexdigest()
def rank(key, domain, value): return hmac.new(key, domain.encode()+b'\x00'+canon(value), hashlib.sha256).digest()
def exclusive(path, data, mode=0o600):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, mode)
    with os.fdopen(fd, 'wb') as f: f.write(data); f.flush(); os.fsync(f.fileno())

os.umask(0o077)
BASE.mkdir(mode=0o700, parents=True, exist_ok=True)
run = BASE / 'cladder-v1-attempt2'
run.mkdir(mode=0o700)
raw={name:(SOURCE/name).read_bytes() for name in EXPECTED}
if any(digest(raw[n]) != h for n,h in EXPECTED.items()): raise SystemExit('source digest mismatch')
questions=json.loads(raw['cladder-v1-q-balanced.json']); models=json.loads(raw['cladder-v1-meta-models.json'])
by_model={m['model_id']:m for m in models}
if len(questions)!=10112 or len(by_model)!=len(models): raise SystemExit('unexpected source shape')
key=os.urandom(32); salts={part+"_"+label:os.urandom(32) for part in ("development","confirmation","repair") for label in ("roots","inputs","answers")}
entries=collections.defaultdict(list); story_graphs=collections.defaultdict(set)
for q in questions:
    meta=q['meta']; model=by_model[meta['model_id']]
    if (model['story_id'],model['graph_id']) != (meta['story_id'],meta['graph_id']): raise SystemExit('model mapping mismatch')
    entries[(meta['graph_id'],meta['story_id'],meta['model_id'])].append(q)
    story_graphs[meta['story_id']].add(meta['graph_id'])
graphs=sorted({g for g,s,m in entries})
if len(graphs)!=10: raise SystemExit('unexpected topology count')
shared=sorted((s for s,g in story_graphs.items() if len(g)==10), key=lambda s:rank(key,'story',s))
if len(shared)<10: raise SystemExit('insufficient globally separated stories')
partitions={'development':set(shared[:1]),'confirmation':set(shared[1:6]),'repair':set(shared[6:10])}
# Story roots are globally exclusive across partitions; unused source stories remain unused.
chosen={}
for part, count in [('development',1),('confirmation',4),('repair',1)]:
    selected=[]
    for graph in graphs:
        grouped=collections.defaultdict(list)
        for (g, story, model_id), qs in entries.items():
            if g==graph and story in partitions[part]:
                grouped[story].append((model_id,qs))
        stories=sorted(grouped, key=lambda s:rank(key,part+':story:'+graph,s))
        if len(stories)<count: raise SystemExit('insufficient eligible stories for a topology and partition')
        for story in stories[:count]:
            mid, qs=min(grouped[story],key=lambda x:rank(key,part+':model:'+graph,x[0]))
            for rung in ('1','2','3'):
                possible=[v for v in qs if str(v['meta']['rung'])==rung]
                if not possible: continue
                q=min(possible,key=lambda x:rank(key,part+':question:'+graph,x['question_id']))
                selected.append({'graph_id':graph,'story_id':story,'model_id':mid,'question_id':q['question_id'], 'rung':rung, 'background':by_model[mid]['background'],'given_info':q['given_info'],'question':q['question'],'answer':q['answer']})
    chosen[part]=sorted(selected,key=lambda x:rank(key,part+':order',x['question_id']))
private={'version':1,'partitions':{k:sorted(v) for k,v in partitions.items()},'selected':chosen,'key_hex':key.hex(),'salts_hex':{k:v.hex() for k,v in salts.items()},'source_sha256':EXPECTED}
exclusive(run/'private.json',canon(private)+b'\n')
commits={}
for part,items in chosen.items():
    for label, obj in [('roots',[(x['graph_id'],x['story_id'],x['model_id']) for x in items]),('inputs',[{k:x[k] for k in ('background','given_info','question')} for x in items]),('answers',[x['answer'] for x in items])]:
        commits[part+'_'+label]=digest(b'violet-x29-cladder-v1\x00'+label.encode()+b'\x00'+part.encode()+b'\x00'+salts[part+'_'+label]+canon(obj))
commit={'version':1,'source_sha256':EXPECTED,'counts':{k:len(v) for k,v in chosen.items()},'commitments':commits,'salt_hashes':{k:digest(v) for k,v in salts.items()},'caveat':'Stories are disjoint across partitions; shared stories can occur in different topology clusters within a partition. Independence must be established before inference.'}
exclusive(run/'commitment.json',canon(commit)+b'\n')
# Only development public prose is projected. No official IDs, answers, reasoning or model metadata.
lines=[]
for i,x in enumerate(chosen['development']):
    lines.append(canon({'id':f'dev-{i:03d}',**{k:x[k] for k in ('background','given_info','question')}}))
exclusive(DEV,b'\n'.join(lines)+b'\n')
print(json.dumps({'counts':commit['counts'],'commitment_sha256':digest((run/'commitment.json').read_bytes()),'development_projection_sha256':digest(DEV.read_bytes())},sort_keys=True))
