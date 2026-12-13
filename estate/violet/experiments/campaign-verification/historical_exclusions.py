#!/usr/bin/env python3
"""Derive historical X16 exclusion digests locally; never emit private rows."""
import hashlib
import json
import os
from pathlib import Path
import sys

FAMILY={'+':'sum','-':'sum','*':'product','min':'extremum','max':'extremum',
        '<':'order','<=':'order','>':'order','>=':'order','==':'equality','!=':'equality'}

def canonical_bytes(v): return json.dumps(v,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def digest(v): return hashlib.sha256(canonical_bytes(v)).hexdigest()
def shape(case,bits,projection):
    choices=case['choices']
    def category(s): return 'var' if s in ('x','y') else 'literal'
    def op(o):
        if 'fixed' in o:return FAMILY[o['fixed']]
        i=o['slot']
        return 'hole:'+','.join(sorted(choices[i])) if projection else FAMILY[choices[i][int(bits[i])]]
    def node(x):
        k=x['node']
        if k in ('x','y'):return 'var'
        if k=='literal':return 'literal'
        if k=='value_slot':
            i=x['slot']
            return 'hole:'+','.join(sorted(category(v) for v in choices[i])) if projection else category(choices[i][int(bits[i])])
        if k=='binary':
            children=sorted((node(x['left']),node(x['right'])))
            return '('+'|'.join((op(x['op']),*children))+')'
        if k=='branch':
            t=x['test']; test=sorted((node(t['left']),node(t['right'])))
            branches=sorted((node(x['then']),node(x['else'])))
            return '('+'|'.join(('if',op(t['op']),*test,*branches))+')'
        raise ValueError('unexpected AST node')
    return node(case['ast'])

def derive(directory, behavior_paths, output):
    identities=[]; counts={'train':0,'dev_matched':0,'dev_shift':0}
    for split in ('train','dev'):
        rows=[json.loads(s) for s in (directory/f'{split}-oracle.jsonl').read_text().splitlines()]
        declared=[json.loads(s) for s in (directory/f'{split}-identities.jsonl').read_text().splitlines()]
        behavior=json.loads(Path(behavior_paths[split]).read_text())
        if len(rows)!=len(declared) or len(rows)!=len(behavior):raise ValueError('incomplete rows')
        for row,old in zip(rows,declared):
            if row['id']!=old['id']:raise ValueError('id mismatch')
            result={'root':digest(shape(row['case'],row['original_bits'],False)),
                    'projection':digest(shape(row['case'],row['original_bits'],True)),
                    'behavior':behavior[row['id']]}
            if result!={k:old[k] for k in ('root','projection','behavior')}:
                raise ValueError('independent vs declared identity mismatch')
            counts['train' if split=='train' else 'dev_'+row['stratum']]+=1
            identities.append(result)
    if counts!={'train':512,'dev_matched':64,'dev_shift':64}:raise ValueError('cohort counts')
    for field in ('root','projection','behavior'):
        if len({r[field] for r in identities})!=640:raise ValueError('duplicate exclusion identity')
    identities.sort(key=lambda r:r['root'])
    manifest={'schema':'violet/X-16/v1.1/historical-exclusion',
              'cohort':'X-16 v1 Python development qualification','counts':counts,'identities':identities}
    data=canonical_bytes(manifest)+b'\n'
    fd=os.open(output,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
    with os.fdopen(fd,'wb') as f:f.write(data);f.flush();os.fsync(f.fileno())
    return {'counts':counts,'rows':len(identities),'declared_identity_mismatches':0,'archive_sha256':hashlib.sha256(data).hexdigest()}

if __name__=='__main__':
    print(json.dumps(derive(Path(sys.argv[1]),{'train':sys.argv[2],'dev':sys.argv[3]},sys.argv[4]),sort_keys=True))
