#!/usr/bin/env python3
"""Aggregate fixed source-root exact grades without releasing private keys."""
import collections,hashlib,hmac,json,sys
from pathlib import Path
p=Path(sys.argv[1]);raw=p.read_bytes();assert hashlib.sha256(raw).hexdigest()==sys.argv[2];D=Path('/data/violet/x29-runs/custody');pub=json.loads((D/'rule-native-v1/private.json').read_bytes());old=json.loads((D/'rules-v1/private.json').read_bytes());key=bytes.fromhex(pub['key']);canon=lambda x:json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode();tag=lambda domain,v:hmac.new(key,domain.encode()+b'\0'+canon(v),hashlib.sha256).hexdigest()[:24];category={}
for domain,panel,field in [('conceptarc','conceptarc_confirmation','family'),('cogs','cogs_confirmation','category')]:
 for x in old['panels'][panel]:category[tag('root',[domain,x['root']])]=x[field]
truth=pub['truth'];assert set(category)==set(truth);pred={}
for line in raw.splitlines():
 x=json.loads(line);k=(x['id'],x['arm']);assert x['id'] in truth and k not in pred and x['dataset']==truth[x['id']]['dataset'];pred[k]=x
arms=('flat_off','flat_on','structured_off','structured_on','general_control');counts=collections.defaultdict(lambda:[0,0,0,0,0])
for ident,t in truth.items():
 for arm in arms:
  x=pred.get((ident,arm));missing=x is None;status=x.get('status') if x else None;value=x.get('prediction') if x else None;valid=status=='answered';gold=t['gold'];correct=valid and ((' '.join(value.split())==' '.join(gold.split())) if t['dataset']=='cogs' and isinstance(value,str) else value==gold)
  for group in [f'{t["dataset"]}/{arm}/all',f'{t["dataset"]}/{arm}/{category[ident]}']:
   q=counts[group];q[0]+=1;q[1]+=valid;q[2]+=correct;q[3]+=missing;q[4]+=not missing and not valid
print(json.dumps({'counts_n_answered_exact_missing_invalid':dict(sorted(counts.items())),'scope':'descriptive local native exactness, source roots disjoint but familiar families recur'},sort_keys=True,indent=2))
