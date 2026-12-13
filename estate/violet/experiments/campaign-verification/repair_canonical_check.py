#!/usr/bin/env python3
"""Detect a conservative subset of repair AST equivalences across splits.

Canonicalizes slot numbering and option order, global x/y renaming, and
commutative fixed/slot binary operations where both options are commutative.
Retains literal values, tree shape, operator/choice families and branch order;
therefore this check is not a complete skeleton-family equivalence proof.
"""
import hashlib
import json
from collections import Counter
from pathlib import Path
import sys

COMMUTATIVE = {'+', '*', 'min', 'max', '==', '!='}

def canonical(case, swap):
    choices=case['choices']
    def token(s):
        return {'x':'y','y':'x'}.get(s,s) if swap else s
    def op(o):
        if 'fixed' in o: return ('fixed', token(o['fixed']))
        return ('choice', *sorted(token(v) for v in choices[o['slot']]))
    def walk(node):
        kind=node['node']
        if kind in ('x','y'): return ('var',token(kind))
        if kind=='literal': return ('literal',node['value'])
        if kind=='value_slot': return ('value-choice',*sorted(token(v) for v in choices[node['slot']]))
        if kind=='binary':
            operator=op(node['op']); left=walk(node['left']); right=walk(node['right'])
            if all(x in COMMUTATIVE for x in operator[1:]) and repr(left)>repr(right): left,right=right,left
            return ('binary',operator,left,right)
        if kind=='branch':
            t=node['test']; operator=op(t['op']); left=walk(t['left']); right=walk(t['right'])
            if all(x in COMMUTATIVE for x in operator[1:]) and repr(left)>repr(right): left,right=right,left
            return ('branch',operator,left,right,walk(node['then']),walk(node['else']))
        raise ValueError('unknown node')
    return repr(walk(case['ast'])).encode()

def run(directory):
    sets={}; counts={}
    for split in ('train','dev'):
        rows=[json.loads(line) for line in (directory/f'{split}-public.jsonl').read_text().splitlines()]
        keys=[hashlib.sha256(min(canonical(row['case'],False),canonical(row['case'],True))).digest() for row in rows]
        c=Counter(keys); sets[split]=set(keys)
        counts[split]={'roots':len(rows),'classes':len(c),'duplicate_classes':sum(v>1 for v in c.values())}
    counts['cross_split_classes']=len(sets['train'] & sets['dev'])
    return counts

if __name__=='__main__':
    print(json.dumps(run(Path(sys.argv[1])),sort_keys=True))
