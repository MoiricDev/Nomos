#!/usr/bin/env python3
"""Strict aggregate score; potential credits require separately bound source review."""
import argparse, hashlib, json, pathlib

def sha(b): return hashlib.sha256(b).hexdigest()
def data(p): return pathlib.Path(p).read_bytes()
def lines(b): return [json.loads(x) for x in b.splitlines() if x.strip()]
def main():
 p=argparse.ArgumentParser()
 for x in ('roster','cards','key','outputs','review','controls','out'):p.add_argument('--'+x,required=True)
 a=p.parse_args(); rb=data(a.roster); kb=data(a.key); ob=data(a.outputs); roster=lines(rb); outputs=lines(ob); key=json.loads(kb)['cases']; review=json.loads(data(a.review)); controls=json.loads(data(a.controls))
 expected={'roster_sha256':sha(rb),'key_sha256':sha(kb),'outputs_sha256':sha(ob),'cards_sha256':sha(data(a.cards))}
 if review.get('binding')!=expected or controls.get('binding')!=expected:raise ValueError('review binding mismatch')
 if len(roster)!=24 or len(outputs)>24 or len({r['case_id'] for r in roster})!=24 or len({r['case_id'] for r in outputs})!=len(outputs):raise ValueError('cohort coverage mismatch')
 rows={r['case_id']:r for r in outputs}; films={}; pending=[]
 if set(rows)-{r['case_id'] for r in roster}:raise ValueError('unknown output identity')
 for case in roster:
  i=case['case_id']; row=rows.get(i)
  if row is None:row={**case,'arms':{'flat':{'status':'unavailable'},'checked':{'status':'unavailable'}}}
  if any(row.get(x)!=case[x] for x in ('source_id','pair_id','cutoff_ms','withheld_ms')) or set(row['arms'])!={'flat','checked'}:raise ValueError('case binding mismatch')
  film=films.setdefault(case['source_id'],{'n':0,'flat':0,'checked':0,'advances':0,'regressions':0});film['n']+=1; scores={}
  for arm in ('flat','checked'):
   answer=row['arms'][arm]; exact=answer.get('status')=='answered' and isinstance(answer.get('answer'),str) and answer['answer'].strip() in key[i]['aliases']; supported=False
   if exact and answer.get('citations'):
    decision=review.get('decisions',{}).get(i+'.'+arm)
    if not isinstance(decision,dict) or type(decision.get('source_entails')) is not bool or type(decision.get('retained_entails')) is not bool or not decision.get('reason'):
     pending.append(i+'.'+arm)
    else:supported=decision['source_entails'] and decision['retained_entails']
   scores[arm]=int(exact and supported);film[arm]+=scores[arm]
  film['advances']+=int(scores['checked']>scores['flat']);film['regressions']+=int(scores['flat']>scores['checked'])
 if any(f['n']!=8 for f in films.values()) or len(films)!=3:raise ValueError('film denominator mismatch')
 complete=controls.get('complete') is True and type(controls.get('false_verified')) is int and controls['false_verified']>=0
 net=sum(f['advances']-f['regressions'] for f in films.values()); positive=sum(f['advances']>f['regressions'] for f in films.values())
 result={'binding':expected,'films':films,'net_advances':net,'positive_net_films':positive,'false_verified_controls':controls.get('false_verified') if complete else None,'pending_review_count':len(pending),'promotion':None if pending or not complete else net>=3 and positive>=2 and controls['false_verified']==0}
 pathlib.Path(a.out).write_text(json.dumps(result,sort_keys=True,indent=2)+'\n')
 print(json.dumps(result,sort_keys=True))
if __name__=='__main__':main()
