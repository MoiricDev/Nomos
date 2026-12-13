"""Synthetic scoring boundary checks, no held data."""
import hashlib,json,pathlib,subprocess,sys,tempfile
S=pathlib.Path(__file__).with_name('video_score.py')
with tempfile.TemporaryDirectory() as d:
 p=pathlib.Path(d); sha=lambda b:hashlib.sha256(b).hexdigest()
 def save(n,x):
  b=(json.dumps(x,sort_keys=True)+'\n').encode();(p/n).write_bytes(b);return b
 roster=[{'case_id':str(i),'source_id':str(i//8),'pair_id':str(i//2),'cutoff_ms':10,'withheld_ms':[]} for i in range(24)]
 rb=b''.join((json.dumps(x)+'\n').encode() for x in roster);(p/'r').write_bytes(rb)
 cards=save('c',[]); key=save('k',{'cases':{str(i):{'aliases':['1']} for i in range(24)}})
 arm={'status':'answered','answer':'1','citations':[{'alias':'a'}]}; wrong={'status':'answered','answer':'2','citations':[{'alias':'a'}]}
 rows=[{**r,'arms':{'flat':wrong,'checked':arm if int(r['case_id']) in [0,1,8] else wrong}} for r in roster];ob=b''.join((json.dumps(x)+'\n').encode() for x in rows);(p/'o').write_bytes(ob)
 binding={'roster_sha256':sha(rb),'cards_sha256':sha(cards),'key_sha256':sha(key),'outputs_sha256':sha(ob)}
 review={'binding':binding,'decisions':{str(i)+'.checked':{'source_entails':True,'retained_entails':True,'reason':'synthetic'} for i in (0,1,8)}}
 save('v',review);save('t',{'binding':binding,'complete':True,'false_verified':0})
 cmd=[sys.executable,'-B',str(S),'--roster',str(p/'r'),'--cards',str(p/'c'),'--key',str(p/'k'),'--outputs',str(p/'o'),'--review',str(p/'v'),'--controls',str(p/'t'),'--out',str(p/'result')]
 def run():return json.loads(subprocess.check_output(cmd))
 assert run()['promotion'] is True
 review['decisions'].pop('0.checked');save('v',review);assert run()['promotion'] is None
 review['decisions']['0.checked']={'source_entails':True,'retained_entails':True,'reason':'synthetic'};save('v',review);save('t',{'binding':binding,'complete':True,'false_verified':1});assert run()['promotion'] is False
 ob=b''.join((json.dumps(x)+'\n').encode() for x in rows[:-1]);(p/'o').write_bytes(ob);binding['outputs_sha256']=sha(ob);review['binding']=binding;save('v',review);save('t',{'binding':binding,'complete':True,'false_verified':0});assert run()['films']['2']['n']==8
 print('synthetic aggregate, missing-case, pending-review and false-promotion gates passed')
