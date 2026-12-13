#!/usr/bin/env python3
"""Grade frozen finite causal transformations at dependent parent-pair level."""
import collections,hashlib,json,sys
from pathlib import Path
assert len(sys.argv)==4;raw=Path(sys.argv[2]).read_bytes();assert hashlib.sha256(raw).hexdigest()==sys.argv[3];truth=json.loads(Path(sys.argv[1]).read_bytes())['truth'];pred={}
for line in raw.splitlines():
 x=json.loads(line);assert x['id'] in truth and x['id'] not in pred;pred[x['id']]=x
pairs=collections.defaultdict(dict)
for ident,t in truth.items():
 group=(t['graph'],t['root'],t['rung'],t['estimand']);variant=t['variant'];assert variant not in pairs[group];p=pred.get(ident,{});pairs[group][variant]={'gold':t['answer'],'scores':{arm:p.get(arm)==t['answer'] for arm in ('causal','association','prior')}}
counts=collections.defaultdict(lambda:[0,0,0,0])
for (graph,root,rung,estimand),v in pairs.items():
 assert {'base','rename'}<=v.keys()
 for variant in ('rename','sham','flip'):
  if variant not in v:continue
  assert (v['base']['gold']!=v[variant]['gold'])==(variant=='flip')
  for arm in ('causal','association','prior'):
   a=v['base']['scores'][arm];b=v[variant]['scores'][arm];s=counts[f'{rung}/{estimand}/{variant}/{arm}'];s[0]+=1;s[1]+=a;s[2]+=b;s[3]+=a and b
print(json.dumps({'counts_pairs_base_correct_variant_correct_both_correct':dict(sorted(counts.items())),'groups':len(pairs),'expected_rows':len(truth),'actual_rows':len(pred),'scope':'finite synthetic dependent parent/transforms only; absent flips not backfilled; not official CLadder or confirmatory'},sort_keys=True,indent=2))
