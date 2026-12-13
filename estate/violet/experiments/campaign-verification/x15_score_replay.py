#!/usr/bin/env python3
"""Independently replay seed-11 X15 development without printing case labels."""
import collections
import hashlib
import json
from pathlib import Path
import statistics
import sys


def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()
def read(path): return json.loads(path.read_text())
def jsonl(path): return [json.loads(s) for s in path.read_text().splitlines()]
def replay(base,plan_path,public_path):
    base=Path(base); plan_path=Path(plan_path); public_path=Path(public_path)
    prepared=read(base/'prepared.json'); actual=read(base/'development-result.json')
    if digest(public_path)!=prepared['cases_sha256'] or digest(plan_path)!=prepared['plan_sha256']:
        raise ValueError('input lock mismatch')
    roots=read(plan_path)['roots']; labels={}
    for r in roots:
        for q in r['queries']:
            if q['id'] in labels: raise ValueError('duplicate plan case')
            labels[q['id']]=q['reachable']
    if len(labels)!=256: raise ValueError('unexpected assigned cases')
    groups={}
    for width in (16,32):
        for lr in ('001','003'):
            config=f'w{width}-lr{lr}'
            for arm in ('alternating','synchronous'):
                groups[f'{config}-{arm}']=(base/'attempts'/config/arm, f'{config}-{arm}')
    for arm in ('bfs','random','majority','logistic','w16-lr001-single_forward','w16-lr003-single_forward'):
        groups[arm]=(base/'attempts'/'controls'/arm,arm if arm=='logistic' or 'single_forward' in arm else None)
    for arm in ('alternating','synchronous'):
        for step in (1,4,8): groups[f'{arm}-s{step}']=(base/'attempts'/'diagnostics'/arm/f's{step}',None)
    out={}
    for name,(path,fit_key) in groups.items():
        inf=path/'inference'; identity=read(inf/'identity.json')
        if identity['cases_sha256']!=prepared['cases_sha256'] or identity['binary_sha256']!=prepared['binaries']['prediction']:
            raise ValueError('inference identity mismatch')
        for f,k in [('predictions.jsonl','predictions_sha256'),('timing.jsonl','timing_sha256')]:
            if digest(inf/f)!=identity[k]: raise ValueError('inference artifact hash mismatch')
        if fit_key:
            fit=read(path/'fit'/'identity.json')
            if fit['binary_sha256']!=prepared['binaries']['fit'] or fit['train_sha256']!=prepared['configuration_sha256'][fit_key] or fit['model_sha256']!=identity['model_sha256']:
                raise ValueError('fit lock mismatch')
            if digest(path/'fit'/'model.json')!=fit['model_sha256'] or digest(path/'fit'/'fit-output')!=fit['fit_output_sha256'] or digest(base/'inputs'/f'{fit_key}.json')!=fit['train_sha256']:
                raise ValueError('fit artifact hash mismatch')
        if name.endswith(('-s1','-s4','-s8')) and digest(path/'model.json')!=identity['model_sha256']:
            raise ValueError('diagnostic model hash mismatch')
        preds=jsonl(inf/'predictions.jsonl'); times=jsonl(inf/'timing.jsonl')
        if len(preds)!=256 or len(times)!=256: raise ValueError('incomplete prediction block')
        p={r['id']:r for r in preds}; t={r['id']:r for r in times}
        if len(p)!=256 or len(t)!=256 or set(p)!=set(labels) or set(t)!=set(labels): raise ValueError('case pairing mismatch')
        statuses=collections.Counter(); correct={}; elapsed=[]
        for ident in labels:
            row=p[ident]; timing=t[ident]; status=row.get('status'); e=timing.get('elapsed_ns')
            if type(e) is not int or e<0: raise ValueError('invalid timing')
            if status not in ('accepted','timeout','invalid_output','candidate_error'): raise ValueError('unknown status')
            if status=='accepted' and (type(row.get('prediction')) is not bool or e>100_000_000): raise ValueError('invalid accepted prediction or deadline')
            if status!='accepted' and row.get('prediction') is not None: raise ValueError('failed prediction carries output')
            statuses[status]+=1; elapsed.append(e)
            correct[ident]=int(status=='accepted' and row['prediction']==labels[ident])
        stratum={s:[] for s in ('matched','depth','topology')}; pair=[]
        for root in roots:
            values=[correct[q['id']] for q in root['queries']]
            if len(values)!=2: raise ValueError('unpaired root')
            stratum[root['stratum']].append(sum(values)/2); pair.append(int(all(values)))
        means={s:sum(v)/len(v) for s,v in stratum.items()}
        out[name]={'correct':sum(correct.values()),'assigned':len(correct),'weighted_accuracy':.5*means['matched']+.25*means['depth']+.25*means['topology'],
                   'stratum_accuracy':means,'pair_both_correct':sum(pair)/len(pair),
                   'median_ns':statistics.median(elapsed),'statuses':dict(statuses),'predictions_sha256':identity['predictions_sha256']}
        frozen=read(path/'score.json')
        if (abs(frozen['whole_query_accuracy']-out[name]['weighted_accuracy'])>1e-12 or frozen['stratum_accuracy']!=means
            or abs(frozen['pair_both_correct']-out[name]['pair_both_correct'])>1e-12 or frozen['statuses']!=dict(statuses)):
            raise ValueError('reported score mismatch')
    # Same weighted primary score; tie breaks choose smaller width and rate.
    choices=[]
    for width in (16,32):
        for lr in ('001','003'):
            config=f'w{width}-lr{lr}'
            choices.append((-min(out[f'{config}-{arm}']['weighted_accuracy'] for arm in ('alternating','synchronous')),width,lr))
    _,width,lr=min(choices); config=f'w{width}-lr{lr}'
    single=min(('001','003'),key=lambda x:(-out[f'w{width}-lr{x}-single_forward']['weighted_accuracy'],x))
    arm_names=['logistic',f'w{width}-lr{single}-single_forward',f'{config}-synchronous']
    control=min(arm_names,key=lambda x:(-out[x]['weighted_accuracy'],out[x]['median_ns'],arm_names.index(x)))
    challenger=out[f'{config}-alternating']; comparator=out[control]
    lift=challenger['weighted_accuracy']-comparator['weighted_accuracy']
    if actual['selected_recurrent']!={'width':width,'learning_rate':float('0.'+lr)} or actual['selected_single_forward_learning_rate']!=float('0.'+single): raise ValueError('grid selection mismatch')
    expected_control='single_forward' if 'single_forward' in control else ('synchronous' if control.endswith('synchronous') else control)
    if actual['selected_primary_control']!=expected_control: raise ValueError('control selection mismatch')
    if actual['threshold_met']!=(lift>=.05): raise ValueError('threshold decision mismatch')
    return {'groups':out,'selected_width':width,'selected_learning_rate':float('0.'+lr),
            'selected_single_forward_learning_rate':float('0.'+single),'selected_control':expected_control,
            'lift':lift,'threshold_met':lift>=.05,'result_sha256':digest(base/'development-result.json')}

if __name__=='__main__':
    print(json.dumps(replay(*sys.argv[1:]),sort_keys=True,allow_nan=False))
