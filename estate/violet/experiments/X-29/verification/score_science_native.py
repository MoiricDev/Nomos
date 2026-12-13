#!/usr/bin/env python3
"""Validate native endpoint/roster and export opaque descriptive pairs."""
import hashlib,hmac,json,os,sys
from pathlib import Path
assert len(sys.argv)==3,'frozen block-hash JSON and its expected SHA required'
B=Path('/data/violet/x29-runs');blob=Path(sys.argv[1]).read_bytes();sha=lambda x:hashlib.sha256(x).hexdigest();assert sha(blob)==sys.argv[2];expected=json.loads(blob);assert set(expected)=={str(x) for x in range(6)}
roster=[json.loads(x) for x in (B/'h3/source-release-v1/scienceworld.jsonl').read_bytes().splitlines()];assert len(roster)==60;byid={x['id']:x for x in roster};assert len(byid)==60 and len({x['task'] for x in roster})==30 and all(sum(y['task']==x['task'] for y in roster)==2 for x in roster)
full=hashlib.sha256();[full.update((B/f'h3/scienceworld-sealed/block-{i}/trajectories.jsonl').read_bytes()) for i in range(6)];assert full.hexdigest()=='4f5196b88bd5e36b412b0532c52509a37e718ce2134f6d72a962dde6002f9ce3'
arms=('flat-off','flat-on','structured-off','structured-on','guarded-timestamp');rows={};traces={};stats={a:{'n':0,'sum_raw_progress':0,'native_failures':0,'completed':0,'harness_restore_flags':0,'action_cap':0} for a in arms}
for block in range(6):
 data=(B/f'h3/scienceworld-sealed/block-{block}/trajectories.jsonl').read_bytes();assert sha(data)==expected[str(block)]
 for line in data.splitlines():
  x=json.loads(line);rid=x['root'];arm=x['arm'];assert rid in byid and arm in arms and (rid,arm) not in rows;case=byid[rid];assert (x['task'],x['variation'])==(case['task'],case['variation']);assert x['condition']=='native-goal';m=x['moves'];assert len(m)==x['candidate_calls']<=50
  raw=x['native_final_score'];assert type(raw) is int and (0<=raw<=100 or raw==-100);assert not m or m[-1]['score']==raw
  if raw==-100:assert x['native_stop'] and x['normalized_progress']==0 and not x['completed'];value={'scienceworld_terminal_failure':-100};score=0
  else:assert abs(x['normalized_progress']-raw/100)<1e-12 and x['completed']==(raw==100 and x['native_goal_flag']);value={'score':raw};score=raw
  rows[rid,arm]=value;traces[rid,arm]=[(z['action'],z['score'],z['done']) for z in m];s=stats[arm];s['n']+=1;s['sum_raw_progress']+=score;s['native_failures']+=raw==-100;s['completed']+=x['completed'];s['harness_restore_flags']+=x['restored_after_first_action'];s['action_cap']+=x['terminal_reason']=='fifty_action_limit'
assert len(rows)==300 and all(s['n']==60 for s in stats.values())
key=os.urandom(32);cohorts={'h3.scienceworld':[{'id':r['id'],'cluster':hmac.new(key,r['task'].encode(),hashlib.sha256).hexdigest()[:24],'max':100} for r in roster]}
comparisons={};descriptive={}
for name,cand,control in [('flat_off','structured-on','flat-off'),('operator_off','structured-on','structured-off'),('guarded_timestamp','structured-on','guarded-timestamp'),('flat_on','structured-on','flat-on')]:
 item={'admitted':False,'evidence':'native source descriptive; correction and matched competent control gates unqualified','rows':[{'id':r['id'],'candidate':rows[r['id'],cand],'control':rows[r['id'],control]} for r in roster]}
 (comparisons if name=='flat_off' else descriptive)['h3.scienceworld.'+name]=item
def put(p,v):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(json.dumps(v,sort_keys=True,separators=(',',':')).encode()+b'\n');f.flush();os.fsync(f.fileno())
out=B/'h3/scienceworld-independent-v1';os.umask(0o077);out.mkdir(mode=0o700);put(out/'cohorts.json',{'cohorts':cohorts});put(out/'evidence.json',{'comparisons':comparisons,'gates':{}});put(out/'descriptive.json',{'comparisons':descriptive});put(out/'aggregate.json',{'arms':stats,'source_block_hashes':expected,'roots_identical_action_score_done':sum(all(traces[r['id'],a]==traces[r['id'],arms[0]] for a in arms) for r in roster),'scope':'descriptive native; task clusters recur; restoration flags are harness reported'});print(json.dumps({p.name:sha(p.read_bytes()) for p in sorted(out.iterdir())},sort_keys=True))
