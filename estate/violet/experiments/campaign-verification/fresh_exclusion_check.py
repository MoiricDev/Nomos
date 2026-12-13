#!/usr/bin/env python3
"""Check fresh roots against frozen historical digests, without outputting rows."""
import collections
import hashlib
import json
from pathlib import Path
import sys
from historical_exclusions import digest,shape

def run(directory,archive,train_behavior,dev_behavior):
    data=archive.read_bytes()
    if hashlib.sha256(data).hexdigest()!='d7a48108d5c7623183046153dc064cebd77d73d99e0e20632f469c738d008576':raise ValueError('historical archive hash mismatch')
    m=json.loads(data)
    if m['schema']!='violet/X-16/v1.1/historical-exclusion' or len(m['identities'])!=640:raise ValueError('invalid historical manifest')
    fields=('root','projection','behavior')
    old={k:{r[k] for r in m['identities']} for k in fields}
    if any(len(old[k])!=640 for k in fields):raise ValueError('invalid historical uniqueness')
    seen={k:set() for k in fields}; overlap=collections.Counter(); mismatches=0; counts=collections.Counter()
    for split,path in [('train',train_behavior),('dev',dev_behavior)]:
        rows=[json.loads(l) for l in (directory/f'{split}-oracle.jsonl').read_text().splitlines()]
        declared=[json.loads(l) for l in (directory/f'{split}-identities.jsonl').read_text().splitlines()]
        behavior=json.loads(path.read_text())
        if len(rows)!=len(declared) or len(rows)!=len(behavior):raise ValueError('row count mismatch')
        for r,d in zip(rows,declared):
            if r['id']!=d['id']:raise ValueError('ID mismatch')
            computed={'root':digest(shape(r['case'],r['original_bits'],False)),
                      'projection':digest(shape(r['case'],r['original_bits'],True)),
                      'behavior':behavior[r['id']]}
            if computed!={k:d[k] for k in fields}:mismatches+=1
            counts['train' if split=='train' else 'dev_'+r['stratum']]+=1
            for k in fields:
                if computed[k] in old[k]:overlap[k]+=1
                if computed[k] in seen[k]:raise ValueError('fresh duplicate identity')
                seen[k].add(computed[k])
    if counts!={'train':512,'dev_matched':64,'dev_shift':64}:raise ValueError('root counts')
    if mismatches or overlap:raise ValueError('identity mismatch or historical collision')
    return {'archive_sha256':hashlib.sha256(data).hexdigest(),'fresh_counts':dict(counts),'declared_digest_mismatches':0,'historical_collisions':{k:overlap[k] for k in fields}}
if __name__=='__main__':
    print(json.dumps(run(*(Path(p) for p in sys.argv[1:])),sort_keys=True))
