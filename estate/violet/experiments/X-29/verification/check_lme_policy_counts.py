#!/usr/bin/env python3
import collections,hashlib,json,sys
p=sys.argv[1];raw=open(p,'rb').read();assert hashlib.sha256(raw).hexdigest()=='1088acffba45999a744968733efe5dae93ff66f0881ba3a5878b02d0e44a4c81';rows=[json.loads(x) for x in raw.splitlines()];assert len(rows)==300
counts=collections.defaultdict(lambda:[0,0,0])
for r in rows:
 c=counts[r['policy']];c[0]+=1;c[1]+=sum(x['binding_updates'] for x in r['ingestion']);c[2]+='grounded_slot' in r['result']
assert len(counts)==5 and all(v==[60,4,0] for v in counts.values());print(json.dumps({'each_five_policies':{'roots':60,'harness_binding_updates':4,'queries_with_grounded_slot':0},'basis':'frozen output records; absent grounded_slot denotes fallback in pinned policy source'}))
