"""Combine independent native cohort and grade exports. No raw source data are released."""
import argparse, hashlib, json
from pathlib import Path
ap=argparse.ArgumentParser()
ap.add_argument('--out',type=Path,required=True)
ap.add_argument('--base-cohort',required=True)
ap.add_argument('--base-grades',required=True)
ap.add_argument('--cohort',action='append',default=[])
ap.add_argument('--evidence',action='append',default=[])
ap.add_argument('--update',type=Path,required=True)
args=ap.parse_args()
def decode(ref):
    digest,filename=ref.split('@',1); data=Path(filename).read_bytes()
    if hashlib.sha256(data).hexdigest()!=digest: raise SystemExit('file digest mismatch')
    return json.loads(data)
cohorts=decode(args.base_cohort)['cohorts']; evidence=decode(args.base_grades); modified=set()
for ref in args.cohort:
    for k,v in decode(ref)['cohorts'].items():
        if k in cohorts and cohorts[k]!=v: raise SystemExit('cohort conflict '+k)
        if len({r['id'] for r in v})!=len(v):raise SystemExit('duplicate cohort source root')
        cohorts[k]=v
for ref in args.evidence:
    digest=ref.split('@')[0];source=decode(ref)
    for k,v in source['comparisons'].items():
        if k in modified or k not in evidence['comparisons'] or v['admitted']:raise SystemExit('unexpected contrast '+k)
        modified.add(k)
        roster={z['id']:z for z in cohorts[k.rsplit('.',1)[0]]}
        if sorted(row['id'] for row in v['rows'])!=sorted(roster): raise SystemExit('incomplete or duplicate '+k)
        for row in v['rows']:
            if set(row)!={'id','candidate','control'}: raise SystemExit('unexpected field '+k)
        v['evidence']=f'Independent custody grade SHA256 {digest}. '+v['evidence']
        evidence['comparisons'][k]=v
    if source['gates']:raise SystemExit('must audit independent gate claims before adding')
updates=json.loads(args.update.read_bytes())
for k,v in updates['gates'].items():
    if k not in evidence['gates'] or set(v)!={'status','evidence'}: raise SystemExit('noncatalog gate '+k)
    evidence['gates'][k]=v
for k,t in updates.get('missing_comparisons',{}).items():
    item=evidence['comparisons'][k]
    if item['rows'] or item['admitted']:raise SystemExit('cannot replace a submitted contrast with a missing reason')
    item['evidence']=t
args.out.mkdir(mode=0o700,exist_ok=False)
for f,x in [('manifest.json',{'cohorts':cohorts}),('grades.json',evidence)]:
    b=json.dumps(x,sort_keys=True,indent=2).encode()+b'\n';p=args.out/f;p.write_bytes(b);p.chmod(0o400)
    print(f,hashlib.sha256(b).hexdigest())
print(len(modified),'new contrasted grade tables')
