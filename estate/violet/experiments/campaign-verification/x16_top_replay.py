#!/usr/bin/env python3
"""Independently regrade frozen X16 top-1 results; output aggregate counts only."""
import collections
import hashlib
import json
from pathlib import Path
import sys

def rows(path):return [json.loads(x) for x in path.read_text().splitlines()]
def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def replay(data,run):
    data,run=Path(data),Path(run)
    oracle=rows(data/'dev-oracle.jsonl'); truth={r['id']:r for r in oracle}
    if len(truth)!=128:raise ValueError('unexpected oracle rows')
    names=['fixed-0','examples-0','frequency-0','lookup-0']+[f'{a}-{r}' for a in ('unary','pairwise','nonlinear') for r in ('0.001','0.01')]
    result={}
    for name in names:
        rank={r['id']:r for r in rows(run/'ranks'/name/'rank'/'predictions.jsonl')}
        files=[run/'top-prefix'/f'{name}.jsonl',run/'top-rest'/f'{name}.jsonl']
        top=sum((rows(p) for p in files),[])
        if len(top)!=128 or len({r['id'] for r in top})!=128 or {r['id'] for r in top}!=set(truth) or set(rank)!=set(truth):raise ValueError('top assignment incomplete')
        strata={s:[] for s in ('matched','shift')}; checks=collections.Counter(); bad=0
        for row in top:
            ident=row['id']; expected=truth[ident]; pred=rank[ident]
            if row['stratum']!=expected['stratum'] or row['rank_status']!=pred['status']:raise ValueError('top rank identity mismatch')
            check=row.get('check'); passed=row['pass_at_1']
            if type(passed) is not bool:raise ValueError('invalid pass1')
            if row.get('oracle_disagreement'):raise ValueError('checker oracle disagreement')
            if pred['status']=='accepted':
                if check is None or check['bits']!=pred['prediction'][0]:raise ValueError('top patch mismatch')
                status=check['status']; checks[status]+=1
                if status in ('match','mismatch'):
                    valid=check['bits'] in expected['valid_bits']
                    if (status=='match')!=valid:bad+=1
                if passed!=(status=='match'):raise ValueError('pass1 status mismatch')
            elif passed or check is not None:raise ValueError('failed ranking received check')
            strata[row['stratum']].append(int(passed))
        if bad:raise ValueError('independent pass oracle mismatch')
        if any(len(v)!=64 for v in strata.values()):raise ValueError('stratum count')
        result[name]={'pass_at_1':sum(sum(v)/len(v) for v in strata.values())/2,
                      'stratum_pass_at_1':{s:sum(v)/len(v) for s,v in strata.items()},'checks':dict(checks),
                      'top_file_sha256':[digest(p) for p in files]}
    selected={}
    for arm in ('unary','pairwise','nonlinear'):
        selected[arm]=min((f'{arm}-0.001',f'{arm}-0.01'),key=lambda k:(-result[k]['pass_at_1'], 0 if k.endswith('0.01') else 1))
    return {'configs':result,'ridge_selected':selected,'scope':'development top-1 replay'}
if __name__=='__main__':print(json.dumps(replay(*sys.argv[1:]),sort_keys=True))
