#!/usr/bin/env python3
"""Synthetic adversarial checks for independent scoring boundaries."""
import hashlib, importlib.util, json, tempfile, unittest
from pathlib import Path
spec=importlib.util.spec_from_file_location('score',Path(__file__).with_name('score.py'));s=importlib.util.module_from_spec(spec);spec.loader.exec_module(s)

def dump(path,obj):path.write_text(json.dumps(obj)+'\n')
def lines(path,rows):path.write_text(''.join(json.dumps(x)+'\n' for x in rows))
class TestScore(unittest.TestCase):
 def setUp(self):
  self.tmp=tempfile.TemporaryDirectory();self.p=Path(self.tmp.name);self.source='noaa';cases=[];controls=[];entries={};ce={}
  for source in s.SOURCES['publisher']:
   for i in range(20):
    c={'case_id':f'{source}-{i}','source_id':source,'prompt':f'Question {i}?','cutoff_ms':100,'withheld_ms':[],'pair_id':None if i<12 else f'{source}-p{(i-12)//2}'};cases.append(c);entries[c['case_id']]={'accepted':['yes'],'supporting_ms':[[10,20]]}
   for phase in ('early','late','masked'):
    c={'case_id':f'{source}-control-{phase}','source_id':source,'prompt':'Control?','cutoff_ms':50 if phase=='early' else 100,'withheld_ms':[[10,20]] if phase=='masked' else [],'pair_id':None};controls.append(c);ce[c['case_id']]={'accepted':['yes'] if phase=='late' else ['unknown'],'supporting_ms':[[10,20]] if phase=='late' else []}
  lines(self.p/'r',cases);lines(self.p/'c',controls)
  dump(self.p/'k',{'roster_sha256':s.digest(self.p/'r'),'sources':{x:{'media_sha256':'fake-source','id':'fake-id'} for x in s.SOURCES['publisher']},'entries':entries});dump(self.p/'ck',{'roster_sha256':s.digest(self.p/'c'),'entries':ce})
  def row(c,arm):
   masked=bool(c['withheld_ms']);rep={'alias':'a','source_id':self.source,'start_ms':10,'end_ms':20,'modality':'speech','text':'Yes.'}; vis=[] if arm=='prior' or masked else [rep];cit=[{'id':'a','source_id':self.source,'start_ms':10,'end_ms':20}] if vis else []
   answer='yes' if vis else None;status='answered' if vis else 'abstained';raw=json.dumps({'answer':answer,'citations':['a'] if cit else []})
   r={'case_id':c['case_id'],'source_id':self.source,'cutoff_ms':c['cutoff_ms'],'withheld_ms':c['withheld_ms'],'pair_id':c['pair_id'],'arm':arm,'prompt':'Question: '+c['prompt'],'max_input_tokens':1536,'max_new_tokens':96,'eligible_report_count':1,'pre_mask_aliases':['a'],'removed_aliases':['a'] if masked else [],'available_evidence':vis,'available_proposals':[],'status':status,'answer':answer,'citations':cit,'raw_output':raw,'prompt_tokens':10}
   r['prompt']=s.render_prompt(c,r);return r
  lines(self.p/'primary.jsonl',[row(c,a) for c in cases if c['source_id']==self.source for a in s.ARMS]);lines(self.p/'controls.jsonl',[row(c,a) for c in controls if c['source_id']==self.source for a in s.ARMS]);self.receipt()
 def tearDown(self):self.tmp.cleanup()
 def receipt(self):
  dump(self.p/'receipt.json',{'source_id':self.source,'cohort':'publisher','source_sha256':'fake-source','publisher_video_id':'fake-id','roster_sha256':s.digest(self.p/'r'),'control_roster_sha256':s.digest(self.p/'c'),'artifacts':{n:s.digest(self.p/n) for n in ('primary.jsonl','controls.jsonl')}})
  dump(self.p/'terminal.json',{'attempt':self.p.name,'command_exit':0,'files':{n:{'sha256':s.digest(self.p/n)} for n in ('receipt.json','primary.jsonl','controls.jsonl')}})
 def args(self):
  from argparse import Namespace
  return Namespace(roster=str(self.p/'r'),key=str(self.p/'k'),controls=str(self.p/'c'),control_key=str(self.p/'ck'),receipt=str(self.p/'receipt.json'),terminal=str(self.p/'terminal.json'),source=self.source,cohort='publisher',out=str(self.p/'queue'),review=str(self.p/'review'),output=str(self.p/'score'))
 def test_pending_and_reviewed_grounding_and_withdrawal(self):
  a=self.args();s.prepare(a);q=s.read(a.out);dump(self.p/'review',{'binding':q['binding'],'decisions':{}});s.score(a);x=s.read(self.p/'score');self.assertIsNone(x['decision']);self.assertGreater(len(x['pending_review']),0)
  decisions={v['id']:({'source_entails':True,'retained_report_entails':True,'reason':'verified'} if v['kind']=='grounding' else {'residual_support_absent':True,'reason':'verified'}) for v in q['review_queue']};dump(self.p/'review',{'binding':q['binding'],'decisions':decisions});(self.p/'score').unlink();s.score(a);x=s.read(self.p/'score');self.assertEqual(x['decision'],{'flat_grounded':8,'journal_grounded':8,'withdrawal_eligible':1,'withdrawal_abstained':1})
  one=next(k for k in decisions if k.startswith('primary:') and k.endswith(':typed'));decisions[one]['retained_report_entails']=False;dump(self.p/'review',{'binding':q['binding'],'decisions':decisions});(self.p/'score').unlink();s.score(a);self.assertEqual(s.read(self.p/'score')['arms']['typed']['grounded'],19)
 def test_mask_leak_is_rejected(self):
  rows=s.jsonl(self.p/'controls.jsonl');row=next(x for x in rows if x['case_id'].endswith('-masked') and x['arm']=='typed');row['available_evidence']=[{'alias':'a','source_id':self.source,'start_ms':10,'end_ms':20,'modality':'speech','text':'yes'}];lines(self.p/'controls.jsonl',rows);self.receipt()
  with self.assertRaises(ValueError):s.prepare(self.args())
 def test_missing_and_duplicate_rows_rejected(self):
  rows=s.jsonl(self.p/'primary.jsonl');rows[-1]=rows[0];lines(self.p/'primary.jsonl',rows);self.receipt()
  with self.assertRaises(ValueError):s.prepare(self.args())
 def test_prompt_and_terminal_tampering_rejected(self):
  rows=s.jsonl(self.p/'primary.jsonl');rows[0]['prompt']+=' leaked future';lines(self.p/'primary.jsonl',rows);self.receipt()
  with self.assertRaises(ValueError):s.prepare(self.args())
 def test_unknown_is_not_null(self):
  self.assertTrue(s.exact_null('{"answer":null,"citations":[]}'));self.assertFalse(s.exact_null('{"answer":"unknown","citations":[]}'))
 def test_aggregate_keeps_full_denominator(self):
  from argparse import Namespace
  s.aggregate(Namespace(scores=[],output=str(self.p/'agg'),coverage=str(self.p/'coverage'),native=None));x=s.read(self.p/'agg');c=s.read(self.p/'coverage');self.assertEqual(c['primary_expected'],120);self.assertEqual(c['primary_enrolled_in_scored_films'],0);self.assertEqual(x['creator'],[None]*3)
class TestNative(unittest.TestCase):
 def test_sealed_batch_and_duplicate_rejection(self):
  import subprocess,sys
  with tempfile.TemporaryDirectory() as d:
   p=Path(d);attempt=p/'run';(attempt/'evidence').mkdir(parents=True)
   roster={'rows':[{'source_id':f'v{i}','split':'development','question_id':i,'cut_frame':-1,'options':['a','b','c']} for i in range(16)]};dump(p/'roster',roster);sha=s.digest(p/'roster');dump(p/'key',{'roster_sha256':sha,'entries':{f'v{i}':{'question_id':i,'answer_id':1} for i in range(16)}})
   projection={'roster_sha256':sha,'split':'development','rows':[{'source_id':f'v{i}','status':'ready','cut_frame':-1,'cutoff':{'mode':'uncut','cut_frame':-1}} for i in range(16)]};dump(attempt/'evidence/projection.json',projection)
   rows=[{'source_id':f'v{i}','question_id':i,'arm':arm,'status':'delivered','answer_id':1} for i in range(16) for arm in ('question_only','transcript','flat','journal')]
   dump(attempt/'evidence/candidates.json',{'roster_sha256':sha,'split':'development','arms':['question_only','transcript','flat','journal'],'projection_sha256':s.digest(attempt/'evidence/projection.json'),'rows':rows})
   dump(attempt/'terminal.json',{'attempt':'run','command_exit':0,'files':{f'evidence/{x}.json':{'sha256':s.digest(attempt/f'evidence/{x}.json')} for x in ('projection','candidates')}})
   bind={'attempt':'run','terminal_sha256':s.digest(attempt/'terminal.json'),'candidates_sha256':s.digest(attempt/'evidence/candidates.json'),'projection_sha256':s.digest(attempt/'evidence/projection.json')};dump(p/'audit',{'roster_sha256':sha,'split':'development','bindings':[bind],'input_isolation_verified':True,'reason':'synthetic'})
   cmd=[sys.executable,'-B',str(Path(__file__).with_name('native_score.py')),'--roster',str(p/'roster'),'--key',str(p/'key'),'--split','development','--terminals',str(attempt/'terminal.json'),'--audit',str(p/'audit'),'--output',str(p/'result')];subprocess.run(cmd,check=True);result=s.read(p/'result');self.assertEqual(result['accounted'],16);self.assertEqual(result['arms']['flat']['correct'],16);self.assertIsNone(result['decision'])
   rows[-1]=rows[0];dump(attempt/'evidence/candidates.json',{'roster_sha256':sha,'split':'development','arms':['question_only','transcript','flat','journal'],'projection_sha256':s.digest(attempt/'evidence/projection.json'),'rows':rows});(p/'result').unlink();self.assertNotEqual(subprocess.run(cmd,capture_output=True).returncode,0)
if __name__=='__main__':unittest.main()
