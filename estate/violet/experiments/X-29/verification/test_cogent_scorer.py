#!/usr/bin/env python3
"""Known-answer denominator and duplicate rejection for CoGenT scorer."""
import json,subprocess,sys,tempfile
from pathlib import Path
binary=sys.argv[1];arms=('flat_off','flat_on','structured_off','structured_on','general_control');keys=[{'id':str(i),'case':{'split':'A' if i%2 else 'B','answer':'yes','focus':{'shape':'cube'}}} for i in range(96)];rows=[{'id':str(i),'dataset':'cogent_raw_image','arm':a,'status':'answered','prediction':'yes'} for i in range(96) for a in arms];rows[0]['prediction']='no';rows[1]['status']='abstained';rows.pop(2)
with tempfile.TemporaryDirectory() as td:
 k=Path(td)/'keys';p=Path(td)/'predictions';k.write_text(json.dumps(keys));p.write_text(''.join(json.dumps(x)+'\n' for x in rows));r=subprocess.run([binary,str(k),str(p)],capture_output=True,text=True,check=True);o=json.loads(r.stdout)['counts_assigned_valid_exact_missing'];assert o['flat_off/all']==[96,96,95,0];assert o['flat_on/all']==[96,95,95,0];assert o['structured_off/all']==[96,95,95,1];p.write_text(p.read_text()+json.dumps(rows[0])+'\n');assert subprocess.run([binary,str(k),str(p)],capture_output=True).returncode!=0
print('known-answer and duplicate-rejection checks passed')
