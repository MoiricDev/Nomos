#!/usr/bin/env python3
"""Score sealed native batches against the independently held official key."""
import argparse, json, hashlib
from collections import Counter
from pathlib import Path
import score

ARMS=('question_only','transcript','flat','journal')
def main():
 p=argparse.ArgumentParser();p.add_argument('--roster',required=True);p.add_argument('--key',required=True);p.add_argument('--split',choices=('development','held'),required=True);p.add_argument('--terminals',nargs='*',default=[]);p.add_argument('--projection-terminal');p.add_argument('--audit',required=True);p.add_argument('--output',required=True);a=p.parse_args()
 roster=score.read(a.roster);key=score.read(a.key);sha=score.digest(a.roster)
 if key['roster_sha256']!=sha:score.fail('native roster and private key mismatch')
 frozen={r['source_id']:r for r in roster['rows'] if r['split']==a.split};expected=16 if a.split=='development' else 64
 if len(frozen)!=expected or any(source not in key['entries'] or key['entries'][source]['question_id']!=r['question_id'] for source,r in frozen.items()):score.fail('invalid native denominator or key')
 seen={};bindings=[];details=[];totals={arm:Counter() for arm in ARMS}
 for terminal_path in a.terminals:
  terminal=score.read(terminal_path);root=Path(terminal_path).parent
  if terminal['attempt']!=root.name or terminal['command_exit']!=0:score.fail('native attempt is not closed and successful')
  candidate=root/'evidence/candidates.json'
  if terminal['files'].get('evidence/candidates.json',{}).get('sha256')!=score.digest(candidate):score.fail('native candidate terminal binding mismatch')
  projection_terminal=score.read(a.projection_terminal) if a.projection_terminal else terminal
  projection_root=Path(a.projection_terminal).parent if a.projection_terminal else root
  if projection_terminal['attempt']!=projection_root.name or projection_terminal['command_exit']!=0:score.fail('native projection attempt not closed and successful')
  projection=projection_root/'evidence/projection.json'
  if projection_terminal['files'].get('evidence/projection.json',{}).get('sha256')!=score.digest(projection):score.fail('native projection terminal binding mismatch')
  if a.projection_terminal:
   launch=score.read(root/'launch.json')
   if str(projection) not in launch['command']:score.fail('inference launch does not name the sealed projection')
  data=score.read(candidate);proj=score.read(projection)
  if data['roster_sha256']!=sha or data['split']!=a.split or data['arms']!=list(ARMS) or data['projection_sha256']!=score.digest(projection) or proj['roster_sha256']!=sha or proj['split']!=a.split:score.fail('native roster or projection mismatch')
  projected={r['source_id']:r for r in proj['rows']}
  if not 0<len(projected)<=16 or len(projected)!=len(proj['rows']) or any(x not in frozen for x in projected):score.fail('invalid native batch')
  for source,r in projected.items():
   if source in seen:score.fail('native source repeated across batches')
   cut=frozen[source]['cut_frame']
   if r['cut_frame']!=cut:score.fail('official cut mismatch')
   if r['status']=='ready':
    c=r['cutoff']
    if cut>=0 and (c['mode']!='exclusive_frame_id' or c['cut_frame']!=cut or c['retained_video_frames']!=cut):score.fail('cut boundary mismatch')
    if cut<0 and (c['mode']!='uncut' or c['cut_frame']!=-1):score.fail('uncut boundary mismatch')
   seen[source]=r
  got=set()
  for row in data['rows']:
   source,arm=row['source_id'],row['arm'];identifier=(source,arm)
   if source not in projected or arm not in ARMS or identifier in got or row['question_id']!=frozen[source]['question_id']:score.fail('invalid native candidate identity')
   got.add(identifier);status=row['status'];ans=row['answer_id']
   if not isinstance(status,str) or (status=='delivered' and (type(ans)!=int or not 0<=ans<len(frozen[source]['options']))) or (status!='delivered' and ans is not None):score.fail('invalid native candidate status')
   correct=status=='delivered' and ans==key['entries'][source]['answer_id'];totals[arm]['enrolled']+=1;totals[arm]['answered']+=status=='delivered';totals[arm]['correct']+=correct;totals[arm]['status_'+status]+=1
   details.append({'source_id':source,'arm':arm,'status':status,'correct':correct})
  if got!={(s,arm) for s in projected for arm in ARMS}:score.fail('missing native candidate rows')
  binding={'attempt':root.name,'terminal_sha256':score.digest(terminal_path),'candidates_sha256':score.digest(candidate),'projection_sha256':score.digest(projection)}
  if a.projection_terminal:binding['projection_terminal_sha256']=score.digest(a.projection_terminal)
  bindings.append(binding)
 audit=score.read(a.audit)
 if audit.get('roster_sha256')!=sha or audit.get('split')!=a.split or audit.get('bindings')!=bindings:score.fail('native audit is not bound to these batches')
 if type(audit.get('input_isolation_verified'))!=bool or not isinstance(audit.get('reason'),str) or not audit['reason'].strip():score.fail('native independent audit missing')
 complete=len(seen)==expected
 result={'roster_sha256':sha,'split':a.split,'expected':expected,'accounted':len(seen),'bindings':bindings,'audit_sha256':score.digest(a.audit),'arms':{arm:dict(totals[arm]) for arm in ARMS},'details':details,'decision':{'accounted':64,'flat_correct':totals['flat']['correct'],'journal_correct':totals['journal']['correct']} if a.split=='held' and complete and audit['input_isolation_verified'] else None}
 score.write(a.output,result)
if __name__=='__main__':
 try:main()
 except (ValueError,KeyError,TypeError,OSError) as e:raise SystemExit(str(e))
