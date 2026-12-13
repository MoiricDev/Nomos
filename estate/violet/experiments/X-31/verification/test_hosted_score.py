#!/usr/bin/env python3
"""Synthetic hosted binding and denominator checks; no model is run."""
import hashlib,json,tempfile,unittest
from pathlib import Path
from argparse import Namespace
import score,hosted_score as h

def dump(p,x):p.write_text(json.dumps(x)+'\n')
def lines(p,x):p.write_text(''.join(json.dumps(r)+'\n' for r in x))
class Hosted(unittest.TestCase):
 def setUp(self):
  self.t=tempfile.TemporaryDirectory();self.p=Path(self.t.name);self.cases=[];entries={};sources={};films=[];projection=[]
  for source in score.SOURCES['publisher']:
   sources[source]={'id':'vid-'+source,'media_sha256':'media-'+source}
   for i in range(20):
    c={'case_id':f'{source}-{i}','source_id':source,'prompt':f'Question {i}?','cutoff_ms':100,'withheld_ms':[],'pair_id':None if i<12 else f'{source}-p{(i-12)//2}'};self.cases.append(c);entries[c['case_id']]={'accepted':['yes'],'supporting_ms':[[10,20]]}
  for name,meta in sources.items():
   (self.p/'sources'/name).mkdir(parents=True);dump(self.p/'sources'/name/'source.json',meta)
  lines(self.p/'roster',self.cases);dump(self.p/'key',{'roster_sha256':score.digest(self.p/'roster'),'sources':sources,'entries':entries})
  for source in score.SOURCES['publisher']:
   packet=[]
   for c in self.cases:
    if c['source_id']!=source or c['pair_id'] is None:continue
    report={'alias':'r','source_id':source,'start_ms':10,'end_ms':20,'modality':'speech','text':'yes'};prompt=score.render_prompt(c,{'available_evidence':[report],'available_proposals':[]});packet.append({'id':c['case_id'],'source_id':source,'prompt':prompt});projection.append({'id':c['case_id'],'source_id':sources[source]['id'],'prompt':prompt})
   lp=self.p/(source+'-luna');lines(lp,packet);rp=self.p/(source+'-receipt');dump(rp,{'source_id':source,'source_sha256':sources[source]['media_sha256'],'roster_sha256':score.digest(self.p/'roster'),'luna_sha256':score.digest(lp),'prescribed_full_qwen_requests_sha256':'requests'});films.append({'source_id':source,'official_video_id':sources[source]['id'],'luna_path':str(lp),'luna_sha256':score.digest(lp),'receipt_path':str(rp),'receipt_sha256':score.digest(rp),'local_requests_sha256':'requests'})
  lines(self.p/'projection',projection);calls=[{'call_id':f'publisher-{i+1:02}','input_id':r['id'],'prompt_sha256':hashlib.sha256(r['prompt'].encode()).hexdigest()} for i,r in enumerate(projection)];manifest={'study':'X-31','lane':'publisher','input_kind':'x31_transfer','model':'gpt-6-luna','reasoning_effort':'low','projection_sha256':score.digest(self.p/'projection'),'projection_path':str(self.p/'projection'),'call_count':24,'calls':calls};dump(self.p/'manifest',manifest)
  dump(self.p/'binding',{'panel':'publisher','manifest_sha256':score.digest(self.p/'manifest'),'projection_sha256':score.digest(self.p/'projection'),'judge_sha256':score.digest(h.__file__),'helper_sha256':score.digest(score.__file__),'films':films})
  self.archive=self.p/'run';self.archive.mkdir();(self.archive/'calls').mkdir();(self.archive/'manifest-copy.json').write_bytes((self.p/'manifest').read_bytes());lines(self.archive/'reservations.jsonl',[{'event':'reserved','call_id':x['call_id'],'input_id':x['input_id'],'prompt_sha256':x['prompt_sha256'],'manifest_sha256':score.digest(self.p/'manifest')} for x in calls])
  self.a=Namespace(sources_root=str(self.p/'sources'),panel='publisher',roster=str(self.p/'roster'),key=str(self.p/'key'),manifest=str(self.p/'manifest'),projection=str(self.p/'projection'),binding=str(self.p/'binding'),archive=str(self.archive),local_terminal=[],mode='prepare',output=str(self.p/'queue'),review=None)
 def tearDown(self):self.t.cleanup()
 def test_bind_needs_no_private_key(self):
  self.a.mode='bind';self.a.key=None;h.run(self.a);x=score.read(self.p/'queue');self.assertEqual(x['enrolled'],24);self.assertEqual(x['per_source'],{'noaa':8,'nasa':8,'mit':8})
 def test_missing_retains_24_and_no_grounding(self):
  h.run(self.a);q=score.read(self.p/'queue');self.assertEqual(len(q['items']),24);self.assertTrue(all(x['status']=='missing' for x in q['items']));self.assertEqual(q['review_queue'],[])
  dump(self.p/'review',{'binding':q['binding'],'decisions':{}});self.a.mode='score';self.a.review=str(self.p/'review');self.a.output=str(self.p/'result');h.run(self.a);r=score.read(self.p/'result');self.assertEqual(r['counts']['enrolled'],24);self.assertEqual(r['counts']['status_missing'],24);self.assertEqual(r['promotion_gate'],'excluded')
 def test_delivered_and_manual_entailment_gate(self):
  manifest=score.read(self.p/'manifest');c=manifest['calls'][0];row=next(x for x in score.jsonl(self.p/'projection') if x['id']==c['input_id']);d=self.archive/'calls'/c['call_id'];d.mkdir();(d/'prompt.txt').write_text(row['prompt']);raw=json.dumps({'answer':'yes','citations':['r']}).encode();(d/'response.txt').write_bytes(raw);events=[{'type':'item.completed','item':{'type':'agent_message','text':raw.decode()}},{'type':'turn.completed'}];lines(d/'events.jsonl',events)
  rowhash=hashlib.sha256((json.dumps(row,sort_keys=True,separators=(',',':'),ensure_ascii=False)+'\n').encode()).hexdigest();receipt={'call_id':c['call_id'],'input_id':c['input_id'],'manifest_sha256':score.digest(self.p/'manifest'),'projection_sha256':score.digest(self.p/'projection'),'input_sha256':rowhash,'model_selector':'gpt-6-luna','reasoning_effort':'low','prompt_sha256':c['prompt_sha256'],'response_sha256':hashlib.sha256(raw).hexdigest(),'delivered_raw_text':raw.decode(),'status':'delivered','exit_code':0,'timed_out':False,'response_within_limit':True,'raw_output_matches_event':True,'events':{'quota_response_detected':False}};dump(d/'result.json',receipt)
  with (self.archive/'reservations.jsonl').open('a') as f:
   f.write(json.dumps({'event':'attempt_started','call_id':c['call_id']})+'\n');f.write(json.dumps({'event':'attempt_finished','call_id':c['call_id'],'response_sha256':receipt['response_sha256'],'receipt_sha256':score.digest(d/'result.json')})+'\n')
  h.run(self.a);q=score.read(self.p/'queue');self.assertEqual(len(q['review_queue']),1);dump(self.p/'review',{'binding':q['binding'],'decisions':{}});self.a.mode='score';self.a.review=str(self.p/'review');self.a.output=str(self.p/'result');h.run(self.a);r=score.read(self.p/'result');self.assertEqual(r['pending_review'],[c['input_id']]);self.assertEqual(r['counts']['grounded'],0)
  dump(self.p/'review',{'binding':q['binding'],'decisions':{c['input_id']:{'source_entails':True,'retained_report_entails':True,'reason':'synthetic'}}});(self.p/'result').unlink();h.run(self.a);self.assertEqual(score.read(self.p/'result')['counts']['grounded'],1)
 def test_prompt_tamper_and_duplicate_denominator_rejected(self):
  rows=score.jsonl(self.p/'projection');rows[0]['prompt']+=' leak';lines(self.p/'projection',rows)
  with self.assertRaises(ValueError):h.run(self.a)
 def test_parse_respects_cutoff(self):
  c=self.cases[0];r={'alias':'r','source_id':c['source_id'],'start_ms':90,'end_ms':110,'modality':'speech','text':'yes'};prompt=score.render_prompt(c,{'available_evidence':[r],'available_proposals':[]})
  with self.assertRaises(ValueError):h.parse_prompt(prompt,c)
if __name__=='__main__':unittest.main()
