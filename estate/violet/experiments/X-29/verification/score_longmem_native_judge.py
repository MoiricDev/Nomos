#!/usr/bin/env python3
"""Recombine blind judge responses, with panel-wide fail-closed calibration."""
import hashlib,json,sys
from collections import defaultdict
from pathlib import Path
D=Path('/data/violet/x29-runs/custody/longmem-native-judge-v1');assert len(sys.argv)==3
raw=Path(sys.argv[1]).read_bytes();assert hashlib.sha256(raw).hexdigest()==sys.argv[2];private=json.loads((D/'private.json').read_bytes());mapping=private['mapping'];seen={}
for line in raw.splitlines():
 x=json.loads(line);assert set(x)=={'id','response'} and x['id'] in mapping and x['id'] not in seen;v=x['response'];seen[x['id']]=v.strip().lower() if isinstance(v,str) and v.strip().isascii() and v.strip().lower() in ('yes','no') else None
complete=set(seen)==set(mapping) and all(v is not None for v in seen.values());controls=all(seen.get(k)==v['expected'] for k,v in mapping.items() if v['kind'] in ('calibration','calibration-duplicate'))
study={v['ident']:seen.get(k) for k,v in mapping.items() if v['kind']=='study'};repeats=[(study.get(v['ident']),seen.get(k)) for k,v in mapping.items() if v['kind']=='study-duplicate'];repeat_ok=all(a is not None and a==b for a,b in repeats);valid=complete and controls and repeat_ok
stats=defaultdict(lambda:{'assigned':0,'exact_positive':0,'candidate_failure':0,'infrastructure_failure':0,'semantic_assigned':0,'semantic_yes':0,'semantic_no':0})
for o in private['outcomes']:
 s=stats[o['arm']];s['assigned']+=1;d=o['determination']
 if d=='semantic':
  s['semantic_assigned']+=1
  if valid:s['semantic_'+study[o['group_id']]]+=1
 else:s[d]+=1
out={'panel_available':valid,'complete':complete,'calibration_pass':controls,'study_repeat_pass':repeat_ok,'study_repeat_count':len(repeats),'submitted':len(seen),'expected':len(mapping),'arms':dict(sorted(stats.items())),'scope':'60 source histories with shared-session dependence; official prompt with different judge model; missing or failed judge invalidates the entire semantic panel'}
print(json.dumps(out,sort_keys=True,indent=2))
