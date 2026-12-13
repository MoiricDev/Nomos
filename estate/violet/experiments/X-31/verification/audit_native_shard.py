#!/usr/bin/env python3
"""Independently audit a sealed held shard without invoking a model."""
import argparse, hashlib, json, os, pathlib, shutil, subprocess, sys, tempfile
from collections import Counter
from fractions import Fraction
import score

ROSTER_SHA='ce3ff2b5f92e2f433bb688f8759da9d4f36406431f832cb01a716b3d575cfb2f'
ADAPTER_SHA='349dbb328b984e52856f1cb31c3e4f973a9cc1da71eec596a7867d13c4474ec3'
REVISION='a48282144f742de01c75ec23eea73123a643cd73'

def main():
 p=argparse.ArgumentParser();p.add_argument('--terminal',required=True);p.add_argument('--roster',required=True);p.add_argument('--workspace',required=True);p.add_argument('--dev-reference',required=True);p.add_argument('--world',required=True);p.add_argument('--output',required=True);a=p.parse_args()
 root=pathlib.Path(a.terminal).parent;term=score.read(a.terminal);launch=score.read(root/'launch.json');e=root/'evidence';workspace=pathlib.Path(a.workspace);roster=score.read(a.roster)
 if term['attempt']!=root.name or term['status']!='passed' or term['command_exit']!=0:score.fail('shard did not close successfully')
 if score.digest(a.roster)!=ROSTER_SHA or len([x for x in roster['rows'] if x['split']=='held'])!=64:score.fail('held roster changed')
 if launch['revision']!=REVISION:score.fail('held launch revision changed')
 for name,meta in term['files'].items():
  path=root/name
  if not path.is_file() or path.stat().st_size!=meta['bytes'] or score.digest(path)!=meta['sha256']:score.fail('closed shard artifact changed')
 adapter=workspace/'experiments/X-31/native/evaluate.py'
 if score.digest(adapter)!=ADAPTER_SHA:score.fail('native evaluation adapter differs from prospective pin')
 sys.path.insert(0,str(workspace/'experiments/X-31/native'));sys.path.insert(0,str(workspace/'experiments/X-30/media'));import evaluate as ev
 projected=score.read(e/'projection.json');data=score.read(e/'candidates.json');ref=score.read(pathlib.Path(a.dev_reference)/'candidates.json')
 if projected['split']!='held' or data['split']!='held' or projected['roster_sha256']!=ROSTER_SHA or data['roster_sha256']!=ROSTER_SHA or data['projection_sha256']!=score.digest(e/'projection.json') or data['adapter_sha256']!=ADAPTER_SHA:score.fail('native candidate identity or projection mismatch')
 if data['arms']!=list(ev.ARMS) or any(data[k]!=ref[k] for k in ('world_sha256','journal_sha256')) or score.digest(a.world)!=data['world_sha256']:score.fail('native model or world pins changed')
 wanted=[x for x in roster['rows'] if x['split']=='held'];rows=projected['rows']; ids=[x['source_id'] for x in rows]
 if len(ids)!=16 or len(set(ids))!=16:score.fail('native shard denominator mismatch')
 start=next((i for i in range(0,64,16) if [x['source_id'] for x in wanted[i:i+16]]==ids),None)
 if start is None:score.fail('native shard differs from registered contiguous partition')
 frozen=wanted[start:start+16]
 speech,vision,bindings=ev.scoped_inputs(rows,frozen,e)  # validates cutoff clocks, per-file hashes, bounded samples and WAV frames
 source_receipt=score.read(pathlib.Path(a.roster).parent/'source/held/acquisition.json');available={x['source_id']:x for x in source_receipt['rows']}
 if source_receipt['roster_sha256']!=ROSTER_SHA:score.fail('native acquisition receipt bound to another roster')
 for r in rows:
  if r['status']=='ready' and (available.get(r['source_id'],{}).get('status')!='ready' or available[r['source_id']]['sha256']!=r['acquired_sha256']):score.fail('native acquisition mismatch')
 observations=score.read(e/'observations.json');states=score.read(e/'journal.json');contexts=score.read(e/'contexts.json');requests=score.read(e/'answer_requests.json');answers=score.jsonl(e/'answer/predictions.jsonl');outcomes={(x['source_id'],x['arm']):x for x in data['rows']}
 if set(observations)!=set(ids) or set(outcomes)!={(i,arm) for i in ids for arm in ev.ARMS}:score.fail('native output row coverage mismatch')
 speech_path=e/'speech-decode/predictions.jsonl';vision_path=e/'vision/predictions.jsonl'
 speech_rows=score.jsonl(speech_path) if speech_path.exists() else [];vision_rows=score.jsonl(vision_path) if vision_path.exists() else []
 spoken={x['id']:x['text'] for x in speech_rows};seen_vision={x['id']:x['text'] for x in vision_rows}
 if len(spoken)!=len(speech_rows) or len(seen_vision)!=len(vision_rows):score.fail('duplicated stage predictions')
 for src in rows:
  expected=[]
  for w in src.get('windows',[]):
   name=f"{src['source_id']}.{w['id']}"; segments=[{'text':spoken[i],'start_ms':lo,'end_ms':hi} for i,lo,hi in bindings[name] if i in spoken]
   actual={'vision':seen_vision.get(name),'speech_segments':segments,'projection_status':'ready','start_ms':w['start_ms'],'end_ms':w['end_ms']}
   pieces,spans=ev.semantic_reports(actual)
   expected.append({'id':w['id'],'start_ms':w['start_ms'],'end_ms':w['end_ms'],'expected_audio':len(bindings[name]),'decoded_audio':len(segments),'decoded_vision':name in seen_vision,'reports':[{'alias':f"{w['id']}.{i}",'span':span,**report} for i,(report,span) in enumerate(zip(pieces,spans,strict=True))]})
  if observations[src['source_id']]!=expected:score.fail('observations differ from source stage outputs')
 regenerated,expected_contexts,pre=ev.answer_requests(frozen,rows,observations,states)
 if requests!=regenerated or contexts!=expected_contexts:score.fail('native actual prompt/context differs from frozen reconstruction')
 predicted={x['id']:x for x in answers}
 if len(predicted)!=len(answers):score.fail('duplicate native model result')
 for req in requests:
  if set(req)!={'id','prompt','max_new_tokens'} or req['max_new_tokens']!=4:score.fail('unexpected native request fields')
  source,arm=req['id'].rsplit('.',1);prompt=ev.ANSWER+ev.wire({'question':next(x for x in frozen if x['source_id']==source)['question'],'options':dict(zip(ev.LETTERS,next(x for x in frozen if x['source_id']==source)['options'],strict=True))}|contexts[req['id']]).decode()
  if req['prompt']!=prompt or outcomes[(source,arm)]['prompt_sha256']!=hashlib.sha256(prompt.encode()).hexdigest():score.fail('native exact prompt mismatch')
  if arm=='question_only' and contexts[req['id']]!={'reports':[]}:score.fail('question-only saw evidence')
  if arm=='journal':
   flat=contexts.get(source+'.flat')
   if flat is None or contexts[req['id']]['reports']!=flat['reports']:score.fail('flat and journal reports differ')
   if not contexts[req['id']].get('provisional_proposals') and req['prompt']!=next(x['prompt'] for x in requests if x['id']==source+'.flat'):score.fail('empty journal prompt differs from flat')
  raw=predicted.get(req['id']);out=outcomes[(source,arm)]
  if raw is None:
   if out['status']=='delivered':score.fail('delivered answer missing model result')
  elif raw.get('status')=='delivered':
   parsed=ev.RESPONSE.fullmatch(raw['text'].strip())
   if parsed and (out['status'],out['answer_id'])!=('delivered',ev.LETTERS.index(parsed[1])):score.fail('answer does not match native model output')
  elif out['status']=='delivered':score.fail('delivered answer differs from model status')
 answer_receipt=score.read(e/'answer/receipt.json');ref_receipt=score.read(pathlib.Path(a.dev_reference)/'answer/receipt.json')
 if answer_receipt.get('artifacts')!=ref_receipt['artifacts'] or answer_receipt.get('candidate_sha256')!=ref_receipt['candidate_sha256']:score.fail('held answer model pins differ from corrected dev')
 replayed=0
 with tempfile.TemporaryDirectory() as tmp:
  tmp=pathlib.Path(tmp)
  for source,state in states.items():
   if 'reason' in state:continue
   allobs=[r for w in observations[source] for r in w['reports']]
   if len(allobs)!=len(state['reports']) or any((x['modality'],x['text'],x['alias'],x['span'])!=(y['modality'],y['text'],y['alias'],y['span']) for x,y in zip(allobs,state['reports'],strict=True)):score.fail('journal report mismatch')
   folder=tmp/source;folder.mkdir();db=e/(source+'.sqlite');shutil.copyfile(db,folder/db.name)
   wal=e/(source+'.sqlite-wal')
   if wal.exists():shutil.copyfile(wal,folder/wal.name)
   shutil.copytree(e/(source+'.sqlite.objects'),folder/(source+'.sqlite.objects'))
   proc=subprocess.run([sys.executable,'-B',str(ev.JOURNAL),'export',str(folder/db.name),a.world],capture_output=True,check=True)
   events=[json.loads(x) for x in proc.stdout.splitlines()]
   if hashlib.sha256(b''.join(ev.wire(x) for x in events)).hexdigest()!=state['export_sha256']:score.fail('independent journal replay hash differs')
   byid={x['id']:x for x in events}
   for report in state['reports']:
    obj=byid.get(report['id'],{}).get('data',{})
    if (obj.get('kind'),obj.get('modality'),obj.get('text'))!=('observe',report['modality'],report['text']):score.fail('journal event report mismatch')
   for claim in state['proposals']:
    obj=byid.get(claim['id'],{}).get('data',{})
    if obj.get('kind')!='propose' or obj.get('claim')!=claim['claim'] or obj.get('evidence')!=claim['evidence']:score.fail('journal event claim mismatch')
   replayed+=1
 result={'attempt':root.name,'terminal_sha256':score.digest(a.terminal),'candidates_sha256':score.digest(e/'candidates.json'),'projection_sha256':score.digest(e/'projection.json'),'roster_sha256':ROSTER_SHA,'source_ids':ids,'held_range':[start,start+16],'projection_statuses':dict(Counter(x['status'] for x in rows)),'request_count':len(requests),'candidate_count':len(outcomes),'journal_replays':replayed,'replay_unavailable':16-replayed,'input_isolation_verified':True,'reason':'Frozen candidate construction, exact answer-free inputs, scoped artifact bindings, masks and independent retained journal replay verified; unavailable stages are preserved as unavailable.','limits':'Static sandbox transport inspection and request reconstruction; this does not independently observe every live process mount. Source acquisition file bytes were not rehashed by this runner.'}
 score.write(a.output,result)
if __name__=='__main__':
 try:main()
 except (ValueError,KeyError,TypeError,OSError,subprocess.SubprocessError) as e:raise SystemExit(str(e))
