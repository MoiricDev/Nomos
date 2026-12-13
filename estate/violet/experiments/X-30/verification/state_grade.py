#!/usr/bin/env python3
"""Score precommitted State views against an independent handwritten answer key."""
import hashlib, json, pathlib, sys

def load(p):
    rows=[json.loads(s) for s in pathlib.Path(p).read_text().splitlines()]
    out={r['id']:r for r in rows}
    if len(out)!=len(rows): raise ValueError('duplicate identifier')
    return out

def references(view):
    return sorted((x['review'],x['proposal'],tuple(sorted(x['observations']))) for x in view['support'])

def support(i,tags):
    return sorted((f'{i}-{t}-r',f'{i}-{t}-p',(f'{i}-{t}-o',)) for t in tags)

def check(v,w,i,tags):
    return {'answer':v['status']==w['status'] and v['value']==w['value'],
            'provenance':references(v)==support(i,tags)}

def main():
    if len(sys.argv)!=4: raise SystemExit('usage: state_grade.py KEY OUTPUT REPORT')
    keys, rows=load(sys.argv[1]),load(sys.argv[2]); report=pathlib.Path(sys.argv[3])
    if len(keys)!=32 or set(keys)!=set(rows): raise ValueError('missing, duplicate or extra rows')
    detail=[]
    arms=('typed','guarded_timestamp') + (('legacy_x29_timestamp',) if all('legacy_x29_timestamp' in r['arms'] for r in rows.values()) else ())
    for i,k in keys.items():
        row=rows[i]; result={'id':i,'kind':k['kind'],'arms':{}}
        reads=row['read_bytes']
        if any(not isinstance(reads[t],int) or not 0 <= reads[t] <= 4096 for t in ('before','after')): raise ValueError('invalid read budget')
        for arm in arms:
            a=row['arms'][arm]; kind=k['kind']
            tags=['b'] if kind in ('correction','retraction') else ['a','b'] if kind in ('independent-conflict','independent-agreement') else ['a']
            result['arms'][arm]={
                'before':check(a['before'],k['before'],i,['a']),
                'after':check(a['after'],k['after'],i,tags),
                'removed':check(a['removed'],k['removed'],i,['a']),
                'rejections':sorted(a['rejected_delta'])==sorted(k['rejected']),
                'restored':a['restored'] is True,
            }
        detail.append(result)
    summary={}
    for arm in arms:
        tests=[d['arms'][arm] for d in detail]
        summary[arm]={**{f'{phase}_{metric}':sum(t[phase][metric] for t in tests) for phase in ('before','after','removed') for metric in ('answer','provenance')}, **{field:sum(t[field] for t in tests) for field in ('rejections','restored')}}
    out={'denominator':32,'summary':summary,'detail':detail,
         'key_sha256':hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest(),
         'output_sha256':hashlib.sha256(pathlib.Path(sys.argv[2]).read_bytes()).hexdigest()}
    with report.open('x') as f: json.dump(out,f,indent=2,sort_keys=True); f.write('\n')
    print(json.dumps(out['summary'],sort_keys=True))
if __name__=='__main__': main()
