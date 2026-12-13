#!/usr/bin/env python3
"""Recompute registered 11-test Holm family from independent case readbacks."""
import hashlib,json,sys
from pathlib import Path
r=Path('/data/violet/public-models/capability-atlas-01/verification')
def read(name): return json.loads((r/name).read_text())
def sha(name): return hashlib.sha256((r/name).read_bytes()).hexdigest()
x=read('ncm-xsum.json'); c=read('cram-02.json'); latent_name = 'latent-text-02.json' if (r/'latent-text-02.json').is_file() else 'latent-text-01.json'; l=read(latent_name); p=read('pusht.json'); d=read('coding.json')['contrasts']; s=read('sequence.json')['arms']
rows=[]
def add(id,source,raw,effect,unit,practical,scope,safeguard=None):
 rows.append({'id':id,'source':source,'raw_p':raw,'effect':effect,'effect_unit':unit,'practical_pass':practical,'safeguard':safeguard,'scope':scope})
add('H1','ncm-xsum.json',x['one_sided_p'],x['mean_difference'],'ROUGE-L points',x['mean_difference']>=2,'Eight XSum source prefixes; scorer-row arithmetic, not independent ROUGE implementation.',{'name':'Fully source-supported nonempty summaries at least lead count','pass':False,'native_supported':0,'lead_supported':8,'evidence':'Grounding primary audit SHA-256 6cd8b09e594c119cc2a4b3ab4743cdfc8cd5d6e0fbc250179f69b18287985c9c; independent reader SHA-256 b491d124c2802dab0c4ac0cc77afd2eb27cfc9d16e1a5bd0b824da24f5dcbce5'})
for ident,task in [('H2','sudoku'),('H3','graph'),('H4','maze_unique')]:
 z=c[task]; effect=(z['wins']-z['losses'])/16
 add(ident,'cram-02.json',z['one_sided_p'],effect,'accuracy fraction',effect>=.05,'16 fresh task-specific supplied pairs; tie-broken option-index rule.')
for ident,task in [('H5','prontoqa_boolean'),('H6','gsm8k_numeric')]:
 z=l.get(task)
 if z:
  effect=(z['native_only']-z['zero_only'])/48
  add(ident,latent_name,z['two_sided_p'],effect,'accuracy fraction',effect>=.05,'48 source-order questions; native versus zero feedback.')
 else: add(ident,None,1.0,None,'accuracy fraction',None,'Unavailable: all 48 frozen CODI outcomes required.')
base=sum(e['persistence_mse'] for e in p['effects'])/24; native=sum(e['native_mse'] for e in p['effects'])/24; rel=(base-native)/base
add('H7','pusht.json',p['one_sided_p'],rel,'relative MSE reduction',rel>=.10,'24 additional published training-corpus clips; factual encoder targets at step 40.')
z=d['H8']; effect=(z['wins']-z['losses'])/30
add('H8','coding.json',z['one_sided_p'],effect,'pass fraction',effect>=.05,'30 public Exercism cases; frozen native verdict mapping.')
a,b=d['H9_parent'],d['H9_sham']; ea=(a['wins']-a['losses'])/30; eb=(b['wins']-b['losses'])/30
add('H9','coding.json',max(a['one_sided_p'],b['one_sided_p']),{'target_minus_parent':ea,'target_minus_sham':eb},'pass fraction',ea>=.05 and eb>=.05,'30 public Exercism cases; conjunction of both controls.')
for ident,model in [('H10','gpt2'),('H11','mamba')]:
 z=s[model]; e=z['weighted_bpb']
 add(ident,'sequence.json',z['one_sided_p'],e,'bits per byte',e>=.01 and z['wins']>=6,'Eight source-prefix articles; target-zero versus matched sham; 1e-6 bpb article tie tolerance.')
ordered=sorted(range(11),key=lambda i:(rows[i]['raw_p'],i)); adjusted=0.
for rank,i in enumerate(ordered):
 adjusted=max(adjusted,min(1.,(11-rank)*rows[i]['raw_p'])); rows[i]['holm_adjusted_p']=adjusted
for row in rows:
 row['statistically_supported']=row['holm_adjusted_p']<=.05 and row['practical_pass'] is True
 row['safeguarded_claim_supported']=row['statistically_supported'] and (row['safeguard'] is None or row['safeguard']['pass'])
sources=sorted({v['source'] for v in rows if v['source']})
out={'protocol_commit':'854602a5b7ec385b84ab9d062dfa0d3ca36512ad','alpha':.05,'method':'Exact conditional sign tests, Holm step-down across all 11; unavailable p=1, H9 max of two p-values.','sources':{name:sha(name) for name in sources},'rows':rows}
Path(sys.argv[1]).write_text(json.dumps(out,indent=2)+'\n')
