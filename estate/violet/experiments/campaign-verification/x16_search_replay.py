#!/usr/bin/env python3
"""Aggregate-only replay of X16 ordered real-checker search outcomes."""
import collections
import hashlib
import json
from pathlib import Path
import sys

def rows(p):return [json.loads(s) for s in p.read_text().splitlines()]
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def replay(data,run,names):
    data,run=Path(data),Path(run)
    truth={r['id']:r for r in rows(data/'dev-oracle.jsonl')}
    if len(truth)!=128:raise ValueError('oracle count')
    result={}
    for name in names:
        ranks={r['id']:r for r in rows(run/'ranks'/name/'rank'/'predictions.jsonl')}
        files=[run/'search-prefix'/f'{name}.jsonl',run/'search-rest'/f'{name}.jsonl']
        observations=sum((rows(p) for p in files),[])
        if len(observations)!=128 or len({r['id'] for r in observations})!=128 or {r['id'] for r in observations}!=set(truth) or set(ranks)!=set(truth):raise ValueError('unpaired search block')
        strata={s:[] for s in ('matched','shift')}; reasons=collections.Counter(); checks=collections.Counter()
        for r in observations:
            ident=r['id']; t=truth[ident]; pred=ranks[ident]; attempts=r['attempts']; elapsed=r['elapsed_ns']; solved=r['solved']
            if r['stratum']!=t['stratum'] or r['rank_status']!=pred['status'] or r.get('oracle_disagreement'):raise ValueError('search identity or oracle disagreement')
            if type(elapsed) is not int or elapsed<0 or type(solved) is not bool or r['observed_checks']!=len(attempts) or len(attempts)>8:raise ValueError('invalid timing/check count')
            if pred['status']=='accepted':
                if [a['bits'] for a in attempts]!=pred['prediction'][:len(attempts)]:raise ValueError('search order mismatch')
            elif attempts:raise ValueError('failed rank produced attempts')
            for a in attempts:
                status=a['status'];checks[status]+=1
                if status in ('match','mismatch') and (status=='match')!=(a['bits'] in t['valid_bits']):raise ValueError('independent check disagrees')
            matches=[i for i,a in enumerate(attempts) if a['status']=='match']
            if matches and matches!=[len(attempts)-1]:raise ValueError('continued after success')
            if solved != bool(matches and elapsed<=5_000_000_000):raise ValueError('solved/deadline mismatch')
            if r['right_censored']!= (not solved):raise ValueError('censor mismatch')
            capped_checks=len(attempts) if solved else 8
            capped_ns=elapsed if solved else 5_000_000_000
            if r['capped_checks']!=capped_checks or r['capped_elapsed_ns']!=capped_ns:raise ValueError('capped cost mismatch')
            reasons[r['reason']]+=1
            strata[r['stratum']].append((int(solved),capped_checks,capped_ns))
        if any(len(v)!=64 for v in strata.values()):raise ValueError('strata mismatch')
        def mean(i):return sum(sum(x[i] for x in v)/len(v) for v in strata.values())/2
        result[name]={'success_under_budget':mean(0),'capped_calls':mean(1),'capped_seconds':mean(2)/1e9,
                      'reasons':dict(reasons),'checks':dict(checks),'files_sha256':[sha(p) for p in files]}
    # Derive both challenger-specific decisions using independently replayed top-1.
    from x16_top_replay import replay as replay_top
    top=replay_top(data,run); ridge=top['ridge_selected']; tm=top['configs']
    arms=['fixed-0','examples-0','frequency-0','lookup-0',ridge['unary'],ridge['pairwise'],ridge['nonlinear']]
    if any(a not in result for a in arms):return {'scope':'partial timed search replay','configs':result,'decision':'incomplete'}
    candidates=[]
    for index,mechanism in ((5,ridge['unary']),(6,ridge['pairwise'])):
        challenger=arms[index]; predecessors=arms[:index]
        strongest=min(predecessors,key=lambda a:(-tm[a]['pass_at_1'],result[a]['capped_seconds'],arms.index(a)))
        controls=set((strongest,mechanism))
        gains={a:tm[challenger]['pass_at_1']-tm[a]['pass_at_1'] for a in controls}
        accuracy=min(gains.values())>=.05
        eligible=[a for a in predecessors if abs(tm[challenger]['pass_at_1']-tm[a]['pass_at_1'])<=.02 and abs(result[challenger]['success_under_budget']-result[a]['success_under_budget'])<=.02]
        if eligible:
            controls.add(min(eligible,key=lambda a:(result[a]['capped_calls'],arms.index(a))))
            controls.add(min(eligible,key=lambda a:(result[a]['capped_seconds'],arms.index(a))))
        savings={};cost=bool(eligible)
        for a in controls:
            if result[a]['capped_calls']<=0 or result[a]['capped_seconds']<=0:raise ValueError('undefined cost comparison')
            calls=1-result[challenger]['capped_calls']/result[a]['capped_calls']
            seconds=1-result[challenger]['capped_seconds']/result[a]['capped_seconds']
            quality=abs(tm[challenger]['pass_at_1']-tm[a]['pass_at_1'])<=.02 and abs(result[challenger]['success_under_budget']-result[a]['success_under_budget'])<=.02
            savings[a]={'calls':calls,'seconds':seconds,'quality_within_two_points':quality}
            cost &= calls>=.20 and seconds>=.20 and quality
        candidates.append({'challenger':challenger,'strongest_control':strongest,'mechanistic_control':mechanism,
                           'accuracy_eligible':accuracy,'accuracy_min_gain':min(gains.values()),'cost_eligible':cost,
                           'cost_controls':sorted(controls),'cost_savings':savings})
    accuracy=[c for c in candidates if c['accuracy_eligible']]
    costs=[c for c in candidates if c['cost_eligible']]
    if accuracy:
        selected=min(accuracy,key=lambda c:(-c['accuracy_min_gain'],result[c['challenger']]['capped_seconds'],arms.index(c['challenger'])))
        decision={'route':'accuracy','challenger':selected['challenger']}
    elif costs:
        selected=min(costs,key=lambda c:(-min(min(v['calls'],v['seconds']) for v in c['cost_savings'].values()),arms.index(c['challenger'])))
        decision={'route':'cost','challenger':selected['challenger']}
    else:decision={'route':'no-advance','challenger':None}
    producer_path=run/'selection.json'; producer=json.loads(producer_path.read_text())
    for name in arms:
        arm=name.rsplit('-',1)[0]; observed=producer['arms'][arm]
        pairs=((observed['pass_at_1'],tm[name]['pass_at_1']), (observed['solved'],result[name]['success_under_budget']),
               (observed['capped_checks'],result[name]['capped_calls']), (observed['capped_elapsed_ns']/1e9,result[name]['capped_seconds']))
        if any(abs(a-b)>1e-10 for a,b in pairs):raise ValueError('selection metrics mismatch')
    for c in candidates:
        arm=c['challenger'].rsplit('-',1)[0]; recorded=producer['contrasts'][arm]
        if recorded['primary']!=c['strongest_control'].rsplit('-',1)[0] or recorded['mechanistic']!=c['mechanistic_control'].rsplit('-',1)[0] or abs(recorded['minimum_accuracy_gain']-c['accuracy_min_gain'])>1e-10:
            raise ValueError('selection controls or gain mismatch')
        if set(recorded['cost_controls'])!={a.rsplit('-',1)[0] for a in c['cost_controls']}:raise ValueError('selection cost controls mismatch')
        minimum=min(min(v['calls'],v['seconds']) for v in c['cost_savings'].values())
        if abs(recorded['minimum_cost_saving']-minimum)>1e-10:raise ValueError('selection saving mismatch')
    if decision['route']=='no-advance' and (producer['decision']!='stop_before_confirmation' or producer['nomination'] is not None):raise ValueError('selection decision mismatch')
    return {'scope':'development timed search replay','configs':result,'candidates':candidates,'decision':decision,'selection_sha256':sha(producer_path),'producer_selection_metrics_match':True}
if __name__=='__main__':print(json.dumps(replay(sys.argv[1],sys.argv[2],sys.argv[3:]),sort_keys=True))
