#!/usr/bin/env python3
"""Reconstruct sequence paired likelihood effects from frozen raw outputs."""
import hashlib, json, math, sys
from pathlib import Path
root = Path('/data/violet/public-models/capability-atlas-01/sequence')
manifest = json.loads((root/'inputs.json').read_text())
def sha(p): return hashlib.sha256(p.read_bytes()).hexdigest()
result = {'inputs_sha256': sha(root/'inputs.json'), 'arms': {}}
old = set(manifest['excluded_test_ids']); all_ids = []
for shard in manifest['shards']:
    assert sha(root/shard['name']) == shard['sha256']
    all_ids += [x['id'] for x in shard['cases']]
assert len(all_ids)==len(set(all_ids))==8 and not old.intersection(all_ids)
for model in ('gpt2','mamba'):
    rows=[]; artifacts={}; headers=[]
    for n in (1,2):
        p=root/f'{model}-{n}'/'predictions.jsonl'; identity=p.parent/'identity.json'
        entries=[json.loads(s) for s in p.read_text().splitlines()]; headers.append(entries[0]); rows.extend(entries[1:])
        artifacts[str(p)]=sha(p); artifacts[str(identity)]=sha(identity)
        assert [x['id'] for x in entries[1:]] == [x['id'] for x in manifest['shards'][n-1]['cases']]
    effects=[]; total=0; weighted=0; restored=True
    for x in rows:
        b=x['prefix_bytes']; s=x['scores']; d=(s['zeroed']['prefix_nats']-s['sham']['prefix_nats'])/(b*math.log(2))
        restored &= abs(s['baseline']['prefix_nats']-s['restored']['prefix_nats'])/(b*math.log(2)) <= 1e-6
        weighted += d*b; total += b
        effects.append({'id':x['id'], 'zero_minus_sham_bpb':d})
    wins=sum(e['zero_minus_sham_bpb']>1e-6 for e in effects); losses=sum(e['zero_minus_sham_bpb'] < -1e-6 for e in effects); ties=8-wins-losses
    p=sum(math.comb(wins+losses,k) for k in range(wins,wins+losses+1))/2**(wins+losses)
    result['arms'][model]={'artifacts':artifacts,'effects':effects,'weighted_bpb':weighted/total,'wins':wins,'losses':losses,'ties':ties,'one_sided_p':p,'restore_pass':restored,
      'tensor_restore_pass':all(h['states']['baseline']['sha256']==h['states']['restored']['sha256'] for h in headers)}
Path(sys.argv[1]).write_text(json.dumps(result,indent=2)+'\n')
