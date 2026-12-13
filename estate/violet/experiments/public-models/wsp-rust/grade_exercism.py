#!/usr/bin/python3
"""Independently replay frozen Exercism canonical and alternate native programs."""
import argparse
from hashlib import sha256
import importlib.util
import json
import math
from pathlib import Path
import tempfile

HERE=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('exercism',HERE/'exercism.py')
e=importlib.util.module_from_spec(spec); spec.loader.exec_module(e)
def digest(path): return sha256(path.read_bytes()).hexdigest()
def main():
    p=argparse.ArgumentParser(); p.add_argument('--fixtures',type=Path,required=True); p.add_argument('--toolchain',type=Path,required=True); p.add_argument('--predictions',type=Path,nargs=3,required=True); p.add_argument('--output',type=Path,required=True); args=p.parse_args()
    e.native.worker_required()
    if args.output.exists(): raise ValueError('output exists')
    public=args.fixtures/'heldout.jsonl'; keypath=args.fixtures/'grader/key.jsonl'; manifest=json.loads((args.fixtures/'manifest.json').read_text())
    if digest(public)!=manifest['heldout_sha256'] or digest(keypath)!=manifest['key_sha256']: raise ValueError('fixture changed')
    held=e.read_jsonl(public); key=e.read_jsonl(keypath)
    if len(held)!=manifest['n'] or len(held)!=len(key) or len({r['id'] for r in held})!=len(held) or [r['id'] for r in held]!=[r['id'] for r in key]: raise ValueError('invalid fixture IDs')
    args.output.mkdir(parents=True); (args.output/'predictions').mkdir()
    hashes=[digest(x) for x in args.predictions]; predictions=[]
    for path,h in zip(args.predictions,hashes):
        b=path.read_bytes()
        if sha256(b).hexdigest()!=h: raise ValueError('prediction changed')
        (args.output/'predictions'/f'{h}.jsonl').write_bytes(b)
        parsed={}; duplicates=set(); malformed=0
        for line in b.decode('utf-8',errors='replace').splitlines():
            try:
                x=json.loads(line); ident=x['id']
                if not isinstance(ident,str) or ident not in {r['id'] for r in held}: malformed+=1; continue
                if ident in parsed: duplicates.add(ident)
                else: parsed[ident]=x
            except (ValueError,TypeError,KeyError): malformed+=1
        predictions.append((parsed,duplicates,malformed))
    cases=[]
    with tempfile.TemporaryDirectory(prefix='exercism-replay-',dir=args.output) as tmp:
        for i,(q,k) in enumerate(zip(held,key)):
            if set(q)!={'id','prefix','suffix','choices'} or k['target'] not in q['choices'] or q['choices'] not in e.PAIRS: raise ValueError('invalid question')
            alt=next(x for x in q['choices'] if x!=k['target']); src=q['prefix']+k['target']+q['suffix']
            if e.digest(src.encode())!=k['upstream_example_sha256'] or e.digest(k['tests'].encode())!=k['upstream_tests_sha256']: raise ValueError('source hash mismatch')
            c=e.run_case(src,k['tests'],k['crate'],args.toolchain,Path(tmp),f'{i}-canonical')
            a=e.run_case(q['prefix']+alt+q['suffix'],k['tests'],k['crate'],args.toolchain,Path(tmp),f'{i}-alternate')
            if c!='pass' or a!='test_failure': raise ValueError(f'native control changed: {q["id"]}: {c}, {a}')
            cases.append({'id':q['id'],'target':k['target'],'alternate':alt,'canonical_native':c,'alternate_native':a})
    if [digest(x) for x in args.predictions]!=hashes or digest(public)!=manifest['heldout_sha256'] or digest(keypath)!=manifest['key_sha256']: raise ValueError('input changed during grading')
    result={'fixture_sha256':digest(public),'key_sha256':digest(keypath),'prediction_sha256':hashes,'cases':cases,'arms':[]}
    for parsed,duplicates,malformed in predictions:
        details=[]
        for q,k in zip(held,key):
            x=parsed.get(q['id']); valid=isinstance(x,dict) and set(x)=={'id','operator'} and x['operator'] in q['choices'] and q['id'] not in duplicates
            op=x['operator'] if valid else None
            details.append({'id':q['id'],'operator':op,'native':'pass' if op==k['target'] else ('test_failure' if op else 'invalid')})
        result['arms'].append({'pass':sum(x['native']=='pass' for x in details),'n':len(details),'malformed_or_unknown':malformed,'duplicate_ids':sorted(duplicates),'cases':details})
    result['comparisons']={}
    # target is second arm; baseline is first, sham third.
    target=result['arms'][1]['cases']
    for label,other in [('target_vs_baseline',result['arms'][0]['cases']),('target_vs_sham',result['arms'][2]['cases'])]:
        wins=sum(a['native']=='pass' and b['native']!='pass' for a,b in zip(target,other)); losses=sum(a['native']!='pass' and b['native']=='pass' for a,b in zip(target,other)); n=wins+losses
        result['comparisons'][label]={'wins':wins,'losses':losses,'one_sided_sign_p':sum(math.comb(n,k) for k in range(wins,n+1))/2**n if n else 1.0}
    (args.output/'scores.json').write_text(json.dumps(result,indent=2,sort_keys=True)+'\n')
if __name__=='__main__': main()
