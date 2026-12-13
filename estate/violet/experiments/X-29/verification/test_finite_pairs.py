import hashlib,json,subprocess,sys,tempfile
from pathlib import Path
with tempfile.TemporaryDirectory() as d:
 d=Path(d);truth={};out=[]
 for v,g in [('base','yes'),('rename','yes'),('sham','yes'),('flip','no')]:
  truth[v]={'graph':'g','root':1,'rung':'r2','estimand':'intervention','variant':v,'answer':g}
  if v!='sham':out.append({'id':v,'causal':g,'association':'no','prior':'no'})
 p=d/'pred';p.write_text(''.join(json.dumps(x)+'\n' for x in out));k=d/'key';k.write_text(json.dumps({'truth':truth}));r=subprocess.run([sys.executable,'experiments/X-29/verification/finite_pair_score.py',str(k),str(p),hashlib.sha256(p.read_bytes()).hexdigest()],capture_output=True,text=True,check=True);c=json.loads(r.stdout)['counts_pairs_base_correct_variant_correct_both_correct'];assert c['r2/intervention/flip/causal']==[1,1,1,1] and c['r2/intervention/sham/causal']==[1,1,0,0] and c['r2/intervention/flip/prior']==[1,0,1,0];p.write_text(p.read_text()+json.dumps(out[0])+'\n');assert subprocess.run([sys.executable,'experiments/X-29/verification/finite_pair_score.py',str(k),str(p),hashlib.sha256(p.read_bytes()).hexdigest()],capture_output=True).returncode!=0
print('finite pair known answers and duplicate rejection passed')
