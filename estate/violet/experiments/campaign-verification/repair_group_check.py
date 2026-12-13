#!/usr/bin/env python3
"""Independently group repair roots and projected skeletons without exposing rows."""
import collections
import json
from pathlib import Path
import sys

FAMILY={'+':'sum','-':'sum','*':'product','min':'extremum','max':'extremum',
        '<':'order','<=':'order','>':'order','>=':'order','==':'equality','!=':'equality'}

def shape(case,bits,projection):
    choices=case['choices']
    def selected(slot):
        return choices[slot][int(bits[slot])]
    def category(token):
        return 'var' if token in ('x','y') else 'literal'
    def operator(item):
        if 'fixed' in item: return ('fixed',FAMILY[item['fixed']])
        i=item['slot']
        return ('hole',*sorted(choices[i])) if projection else ('fixed',FAMILY[selected(i)])
    def order(a,b):
        return tuple(sorted((a,b),key=repr))
    def rec(node):
        n=node['node']
        if n in ('x','y'): return ('var',)
        if n=='literal': return ('literal',)
        if n=='value_slot':
            i=node['slot']
            return ('value-hole',*sorted(category(x) for x in choices[i])) if projection else (category(selected(i)),)
        if n=='binary': return ('binary',operator(node['op']),*order(rec(node['left']),rec(node['right'])))
        if n=='branch':
            t=node['test']
            return ('branch',operator(t['op']),order(rec(t['left']),rec(t['right'])),order(rec(node['then']),rec(node['else'])))
        raise ValueError('unexpected node')
    return rec(case['ast'])

def run(d):
    split_sets={}; report={}
    for split in ('train','dev'):
        public=[json.loads(x) for x in (d/f'{split}-public.jsonl').read_text().splitlines()]
        oracle=[json.loads(x) for x in (d/f'{split}-oracle.jsonl').read_text().splitlines()]
        identity=[json.loads(x) for x in (d/f'{split}-identities.jsonl').read_text().splitlines()]
        if len(public)!=len(oracle) or len(public)!=len(identity):raise ValueError('row counts')
        groups=[]; projections=[]; declared=[]
        for p,o,i in zip(public,oracle,identity):
            if p['id']!=o['id'] or p['id']!=i['id'] or p['case']!=o['case']:raise ValueError('unpaired projections')
            bits=o['original_bits']; case=p['case']
            groups.append(shape(case,bits,False)); projections.append(shape(case,bits,True)); declared.append(i['root'])
        root_to_shape=collections.defaultdict(set); shape_to_root=collections.defaultdict(set)
        for root,group in zip(declared,groups):root_to_shape[root].add(group);shape_to_root[group].add(root)
        report[split]={'rows':len(groups),'root_shape_classes':len(set(groups)),
                       'projected_skeleton_classes':len(set(projections)),
                       'declared_root_ids':len(set(declared)),
                       'declared_roots_with_multiple_shapes':sum(len(v)>1 for v in root_to_shape.values()),
                       'shapes_with_multiple_declared_roots':sum(len(v)>1 for v in shape_to_root.values())}
        split_sets[split]=(set(groups),set(projections),set(declared))
    report['cross_split']={'root_shape_classes':len(split_sets['train'][0]&split_sets['dev'][0]),
                           'projected_skeleton_classes':len(split_sets['train'][1]&split_sets['dev'][1]),
                           'declared_root_ids':len(split_sets['train'][2]&split_sets['dev'][2])}
    return report
if __name__=='__main__': print(json.dumps(run(Path(sys.argv[1])),sort_keys=True))
