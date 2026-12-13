#!/usr/bin/env python3
"""Aggregate-only repair projection, pool and split-integrity audit."""
import hashlib
import json
from pathlib import Path
import sys

def load(path):
    return [json.loads(line) for line in path.read_text().splitlines()]
def compact(obj):
    return json.dumps(obj,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def check(directory):
    d=Path(directory)
    release=json.loads((d/'release.json').read_text())
    for name,digest in release['artifact_sha256'].items():
        if hashlib.sha256((d/name).read_bytes()).hexdigest()!=digest:
            raise ValueError('artifact hash mismatch')
    sets={}
    result={}
    for split in ('train','dev'):
        public=load(d/f'{split}-public.jsonl'); oracle=load(d/f'{split}-oracle.jsonl')
        pools=load(d/f'{split}-pools.jsonl'); identities=load(d/f'{split}-identities.jsonl')
        if not len(public)==len(oracle)==len(pools)==len(identities):
            raise ValueError('projection lengths')
        ids=set(); roots=set(); behaviors=set(); projections=set()
        for p,o,pool,identity in zip(public,oracle,pools,identities):
            ident=p['id']
            if ident in ids or not ident==o['id']==pool['id']==identity['id'] or p['case']!=o['case']:
                raise ValueError('projection identity mismatch')
            ids.add(ident)
            for key,seen in [('root',roots),('behavior',behaviors),('projection',projections)]:
                if identity[key] in seen: raise ValueError('within-split identity duplicate')
                seen.add(identity[key])
            digest=hashlib.sha256(compact(p['case'])).digest()
            if pool['projection_sha256']!=digest.hex(): raise ValueError('pool projection digest')
            n=len(p['case']['choices'])
            expected=[format(i,f'0{n}b') for i in range(1<<n)]
            tie=sorted(expected,key=lambda mask:hashlib.sha256(digest+mask.encode('ascii')).digest())
            if pool['pool']!=expected or pool['tie_order']!=tie: raise ValueError('pool or tie mismatch')
        sets[split]=(ids,roots,behaviors,projections)
        result[split]={'cases':len(ids),'distinct_roots':len(roots),'distinct_behaviors':len(behaviors),'distinct_projections':len(projections)}
    if any(a & b for a,b in zip(sets['train'],sets['dev'])):
        raise ValueError('cross-split collision')
    result['release_sha256']=hashlib.sha256((d/'release.json').read_bytes()).hexdigest()
    result['cross_split_declared_identity_collisions']=0
    return result
if __name__=='__main__':
    print(json.dumps(check(sys.argv[1]),sort_keys=True))
