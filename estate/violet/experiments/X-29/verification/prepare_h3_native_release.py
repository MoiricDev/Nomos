#!/usr/bin/env python3
"""Stage the already committed H3 native roots for descriptive local runs."""
import hashlib,hmac,json,os
from pathlib import Path
B=Path('/data/violet/x29-runs');C=B/'custody';P=B/'h3/source-release-v1';K=C/'h3-native-release-v1';source=B/'h3/source/longmemeval_s_cleaned.json';spriv=json.loads((C/'scienceworld-v1/private.json').read_bytes());lpriv=json.loads((C/'longmem-v1/private.json').read_bytes())
def enc(x):return json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
def sha(x):return hashlib.sha256(x).hexdigest()
def put(p,b):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(b);f.flush();os.fsync(f.fileno())
raw=source.read_bytes();assert sha(raw)=='d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442';data={x['question_id']:x for x in json.loads(raw)};ids=lpriv['confirmation_ids'];assert len(ids)==len(lpriv['components'])==60 and len(spriv['confirmation'])==60
invbytes=(B/'h3/source/scienceworld-inventory.json').read_bytes();assert sha(invbytes)=='97bc1c1a590189c6101395cfe86773cdf4a5064fcf11e704b91a21a794257f33';inventory={x['task']:x for x in json.loads(invbytes)['tasks']};assert len(inventory)==30
science_roots={(x['task'],x['variation']) for x in spriv['confirmation']};repairs={(x['task'],x['variation']) for x in spriv['repair']};assert len(science_roots)==60 and len(repairs)==30 and not science_roots&repairs
assert all(v in inventory[t]['test'] and v not in inventory[t]['dev'] and v not in inventory[t]['train'] for t,v in science_roots|repairs)
assert all(sum(1 for x in science_roots if x[0]==t)==2 for t in inventory)
# Prove exact source-session disjointness from already released public dev roots.
confirm_sessions={y for i in ids for y in data[i]['haystack_session_ids']};dev_sessions={y for i in lpriv['dev_ids'] for y in data[i]['haystack_session_ids']};assert not confirm_sessions&dev_sessions
key=os.urandom(32);salts={x:os.urandom(32) for x in ('science','longmem','map')}
def tag(domain,x):return hmac.new(key,domain.encode()+b'\0'+enc(x),hashlib.sha256).hexdigest()[:24]
science=[];longmem=[];mapping={'science':{},'longmem':{}};cohorts={'h3.scienceworld':[],'h3.longmemeval':[]}
for n,r in enumerate(spriv['confirmation']):
 i=tag('science-root',n);cluster=tag('science-template',r['task']);science.append({'id':i,'task':r['task'],'variation':r['variation']});mapping['science'][i]={'task':r['task'],'variation':r['variation']};cohorts['h3.scienceworld'].append({'id':i,'cluster':cluster,'max':100})
for n,(qid,component) in enumerate(zip(ids,lpriv['components'])):
 r=data[qid];i=tag('longmem-root',n);cluster=tag('longmem-component',component);row={'id':i,'question':r['question'],'question_date':r['question_date'],'haystack_dates':r['haystack_dates'],'haystack_sessions':[[{'role':t['role'],'content':t['content']} for t in sess] for sess in r['haystack_sessions']]};longmem.append(row);mapping['longmem'][i]={'question_id':qid,'component':component};cohorts['h3.longmemeval'].append({'id':i,'cluster':cluster,'max':1})
science.sort(key=lambda x:tag('science-order',x['id'])); arms=['flat-off','flat-on','structured-off','structured-on','guarded-timestamp'];order={x['id']:sorted(arms,key=lambda a:tag('arm-order',[x['id'],a])) for x in science+longmem}
sb=b'\n'.join(enc(x) for x in science)+b'\n';lb=b'\n'.join(enc(x) for x in longmem)+b'\n';ob=enc(order)+b'\n';cb=enc({'cohorts':cohorts})+b'\n';mapping['key']=key.hex();mapping['salts']={k:v.hex() for k,v in salts.items()};mb=enc(mapping)+b'\n'
os.umask(0o077);P.mkdir(mode=0o700);K.mkdir(mode=0o700)
for name,b in [('scienceworld.jsonl',sb),('longmemeval.jsonl',lb),('arm-order.json',ob),('cohorts.json',cb)]:put(P/name,b)
put(K/'private.json',mb)
manifest={'scope':'Original 60 native roots per benchmark; local descriptive only, no registered H3 inference; no official hosted judge. LongMem question_date is trusted-pager-only and must be dropped before candidate queries; answers, source IDs and evidence labels are excluded.','science_count':len(science),'longmem_count':len(longmem),'longmem_session_components':len(set(lpriv['components'])),'exact_development_session_overlap':len(confirm_sessions&dev_sessions),'arms':arms,'source_sha256':sha(raw),'science_inventory_sha256':sha(invbytes),'input_sha256':{'science':sha(sb),'longmem':sha(lb),'order':sha(ob),'cohorts':sha(cb)},'key_commitment':sha(b'h3-map\0'+salts['map']+mb),'salt_hashes':{k:sha(v) for k,v in salts.items()}}
put(P/'manifest.json',enc(manifest)+b'\n');print(json.dumps({'manifest_sha256':sha((P/'manifest.json').read_bytes()),'input_sha256':manifest['input_sha256'],'longmem_session_components':manifest['longmem_session_components'],'exact_dev_overlap':0},sort_keys=True))
