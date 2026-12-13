#!/usr/bin/env python3
"""Select one frozen rule artifact from matched fresh dev stratum grades."""
import hashlib,json,statistics,sys
from fractions import Fraction
from pathlib import Path
assert len(sys.argv)==5,'r1 grade, r1 run dir, r2 grade, r2 run dir'
g1=json.loads(Path(sys.argv[1]).read_bytes());d1=Path(sys.argv[2]);g2=json.loads(Path(sys.argv[3]).read_bytes());d2=Path(sys.argv[4]);arms=('flat_on','structured_on');domains=('conceptarc','cogs')
def strata(g,domain,arm):
 pre=domain+'/'+arm+'/';out={k[len(pre):]:tuple(v) for k,v in g['strata_n_correct'].items() if k.startswith(pre)};assert out and all(n>0 and 0<=v<=n for n,v in out.values());return out
def score(g,arm):return sum((sum((Fraction(v,n) for n,v in strata(g,d,arm).values()),Fraction())/len(strata(g,d,arm)) for d in domains),Fraction())/len(domains)
for arm in arms:
 for d in domains:
  a,b=strata(g1,d,arm),strata(g2,d,arm);assert a.keys()==b.keys() and all(a[k][0]==b[k][0] for k in a)
s1,s2=score(g1,'flat_on'),score(g2,'flat_on');t1,t2=score(g1,'structured_on'),score(g2,'structured_on')
if (s1-s2)*(t1-t2)<0:
 print(json.dumps({'status':'representation_direction_reversal','flat':[str(s1),str(s2)],'structured':[str(t1),str(t2)]},sort_keys=True));raise SystemExit(2)
ident1=json.loads((d1/'identity.json').read_bytes());ident2=json.loads((d2/'identity.json').read_bytes())
for p,i in ((d1,ident1),(d2,ident2)):
 for f in ('predictions','timing'):assert hashlib.sha256((p/(f+'.jsonl')).read_bytes()).hexdigest()==i[f+'_sha256']
 assert i['manifest_sha256']=='2dc4a029eb1775546fbb5bb32f65a6fbac009cab7dacde0e224265e532cef1b1'
latency=None
if s1!=s2:selected=1 if s1>s2 else 2;criterion='weighted_primary_flat_on'
else:
 def timing(p):
  r=[json.loads(x) for x in (p/'timing.jsonl').read_bytes().splitlines()];a=[x for x in r if x['arm']=='flat_on' and x['dataset'] in domains]
  if len(a)!=100 or len({(x['dataset'],x['id']) for x in a})!=100 or any(type(x.get('elapsed_ns')) is not int or x['elapsed_ns']<0 for x in a):return None
  return {(x['dataset'],x['id']):x['elapsed_ns'] for x in a}
 a,b=timing(d1),timing(d2)
 if a is not None and b is not None and a.keys()==b.keys():
  med=lambda values:Fraction(sorted(values)[49]+sorted(values)[50],2);m1,m2=med(a.values()),med(b.values());latency=[str(m1),str(m2)]
  if m1!=m2:selected=1 if m1<m2 else 2;criterion='flat_on_median_latency'
  else:selected=1 if ident1['binary_sha256']<ident2['binary_sha256'] else 2;criterion='lexical_artifact_digest'
 else:selected=1 if ident1['binary_sha256']<ident2['binary_sha256'] else 2;criterion='lexical_artifact_digest_missing_comparable_latency'
result={'selected_revision':f'r{selected}','criterion':criterion,'flat_two_domain_stratum_means':[str(s1),str(s2)],'structured_two_domain_stratum_means':[str(t1),str(t2)],'representation_direction_reversal':(s1-s2)*(t1-t2)<0,'flat_median_latency_ns':latency,'selected_identity':(ident1 if selected==1 else ident2),'scope':'matched fresh development roots; CoGenT common term cancels; source families recur; no confirmation outcomes used'}
print(json.dumps(result,sort_keys=True))
