#!/usr/bin/env python3
"""Aggregate-only X16 ranking and real-check replay. Inputs remain local."""
import collections
import hashlib
import json
from pathlib import Path
import sys

def rows(path):return [json.loads(x) for x in path.read_text().splitlines()]
def filehash(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def replay(data,run):
    data,run=Path(data),Path(run)
    oracle=rows(data/'dev-oracle.jsonl'); pools=rows(data/'dev-pools.jsonl')
    public=rows(run/'ranks'/'public-checks.jsonl')
    if len(oracle)!=128 or len(pools)!=128 or len(public)!=128:raise ValueError('assigned rows')
    truths={r['id']:r for r in oracle}; poolmap={r['id']:r for r in pools}; pub={r['id']:r for r in public}
    if len(truths)!=128 or set(truths)!=set(poolmap) or set(truths)!=set(pub):raise ValueError('dataset ID mismatch')
    configs=['fixed-0','examples-0','frequency-0','lookup-0']+[f'{x}-{r}' for x in ('unary','pairwise','nonlinear') for r in ('0.001','0.01')]
    locked=json.loads((run/'ranks'/'inputs.json').read_text())
    if filehash(data/'release.json')!=locked['release_sha256'] or filehash(data/'dev-public.jsonl')!=locked['public_sha256'] or filehash(data/'dev-pools.jsonl')!=locked['pools_sha256'] or filehash(run/'ranks'/'public-checks.jsonl')!=locked['public_checks_sha256']:
        raise ValueError('locked input hash mismatch')
    out={}
    for name in configs:
        path=run/'ranks'/name/'rank'/'predictions.jsonl'
        identity=json.loads((path.parent/'identity.json').read_text())
        fit=json.loads((path.parent.parent/'fit'/'identity.json').read_text())
        arm,ridge=name.rsplit('-',1)
        if fit.get('phase')!='fit' or fit.get('arguments')!=['/candidate/program','fit','/train/input.json','/out/model.json',arm,'11',ridge]:raise ValueError('fit arguments mismatch')
        train_file=data/('empty-train.jsonl' if name in ('fixed-0','examples-0') else 'train-labels.jsonl')
        if fit['train_sha256']!=filehash(train_file):raise ValueError('fit training input mismatch')
        if identity['binary_sha256']!=locked['binary_sha256'] or fit['binary_sha256']!=locked['binary_sha256'] or identity['cases_sha256']!=locked['public_sha256'] or identity['model_sha256']!=fit['model_sha256'] or filehash(path)!=identity['predictions_sha256'] or filehash(path.parent/'timing.jsonl')!=identity['timing_sha256'] or filehash(path.parent.parent/'fit'/'model.json')!=identity['model_sha256'] or filehash(path.parent.parent/'fit'/'fit-output')!=fit['fit_output_sha256']:
            raise ValueError('ranking fit/identity mismatch')
        predictions=rows(path)
        timings=rows(path.parent/'timing.jsonl')
        time_by_id={t['id']:t['elapsed_ns'] for t in timings}
        if len(timings)!=128 or len(time_by_id)!=128 or set(time_by_id)!=set(truths):raise ValueError('timing IDs')
        if len(predictions)!=128:raise ValueError('ranking count')
        pred={r['id']:r for r in predictions}
        if set(pred)!=set(truths) or len(pred)!=128:raise ValueError('ranking ID mismatch')
        status=collections.Counter(); bad=0; precedence=0
        for ident,r in pred.items():
            s=r['status'];status[s]+=1
            if s not in ('accepted','timeout','invalid_output','candidate_error'):raise ValueError('unknown status')
            if type(time_by_id[ident]) is not int or time_by_id[ident]<0:raise ValueError('invalid timing')
            if s!='accepted':continue
            if time_by_id[ident]>100_000_000:raise ValueError('accepted after deadline')
            ranking=r['prediction']; expected=poolmap[ident]['pool']
            if not isinstance(ranking,list) or len(ranking)!=len(expected) or set(ranking)!=set(expected):bad+=1;continue
            if name!='fixed-0':
                costs=pub[ident]['mismatches']; seq=[costs[x] for x in ranking]
                if seq!=sorted(seq):precedence+=1
        if bad or precedence:raise ValueError('invalid ranking or public-example precedence')
        out[name]={'assigned':128,'statuses':dict(status),'invalid_rankings':bad,'precedence_violations':precedence,'prediction_sha256':filehash(path)}
    return {'scope':'development ranking validation','configs':out,'public_checks_sha256':filehash(run/'ranks'/'public-checks.jsonl')}
if __name__=='__main__':print(json.dumps(replay(*sys.argv[1:]),sort_keys=True))
