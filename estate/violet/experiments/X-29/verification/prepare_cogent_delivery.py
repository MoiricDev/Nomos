#!/usr/bin/env python3
"""Freeze local CoGenT transport only after independent audit and candidate selection."""
import hashlib,json,os,secrets,sys
from pathlib import Path
assert len(sys.argv)==5,'audit result path/hash and selected identity path/hash required'
B=Path('/data/violet/x29-runs');source=B/'custody/cogent-source-census-v1';audit=Path(sys.argv[1]).read_bytes();identity=Path(sys.argv[3]).read_bytes();sha=lambda b:hashlib.sha256(b).hexdigest();assert sha(audit)==sys.argv[2] and sha(identity)==sys.argv[4];assert json.loads((B/'cogent-independent-audit-r2.worker.json').read_bytes())['status']=='passed';assert json.loads((B/'cogent-scorer-build.worker.json').read_bytes())['status']=='passed';assert json.loads((B/'cogent-scorer-test.worker.json').read_bytes())['status']=='passed';check=json.loads(audit);assert check['payload_rows']==check['original_png_and_question_matches']==96 and check['keyed_strata_witness_checks']==6 and check['official_question_image_binding']==96;sel=json.loads(identity);assert sel.get('selected_revision') in ('r1','r2') and sel.get('representation_direction_reversal') is False and len(sel['selected_identity']['binary_sha256'])==64, 'no predeclared selected candidate';source_rows=[json.loads(x) for x in (source/'legal/projection.jsonl').read_bytes().splitlines()];assert len(source_rows)==96 and len({x['id'] for x in source_rows})==96
b=lambda x:json.dumps(x,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode();arms=('flat_off','flat_on','structured_off','structured_on','general_control');rng=secrets.SystemRandom();rng.shuffle(source_rows);rows=[];mapping={};images={}
for x in source_rows:
 ident=x['id'];assert x['image']==f'png/{ident}.png';image=source/'legal'/x['image'];assert sha(image.read_bytes())==x['image_sha256'];images[ident]=x['image_sha256'];order=list(arms);rng.shuffle(order)
 for arm in order:
  evidence={'tokens':x['question'].split()} if arm.startswith('structured') else x['question'];rows.append({'id':ident,'case':{'dataset':'cogent_raw_image','arm':arm,'evidence':evidence}})
assert len(rows)==480;P=B/'h1/cogent-source-release-v1';V=B/'visual-control/cogent-source-release-v1';D=B/'custody/cogent-delivery-v1';os.umask(0o077);P.mkdir();V.mkdir();D.mkdir()
def put(p,data):
 fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
 with os.fdopen(fd,'wb') as f:f.write(data);f.flush();os.fsync(f.fileno())
raw=b'\n'.join(b(x) for x in rows)+b'\n';put(P/'input.jsonl',raw);put(P/'images.json',b(images)+b'\n');blocks=[]
for n in range(12):
 bid=f'block-{n:02}';directory=V/bid;directory.mkdir();cases=[]
 for j,x in enumerate(source_rows[n*8:n*8+8]):
  loc=f'case-{j:02}';mapping[f'{bid}/{loc}']=x['id'];os.link(source/'legal'/x['image'],directory/(loc+'.png'));cases.append({'id':loc,'question':x['question'],'image_sha256':x['image_sha256']})
 data=b'\n'.join(b(x) for x in cases)+b'\n';put(directory/'cases.jsonl',data);blocks.append({'id':bid,'cases_sha256':sha(data)})
put(V/'manifest.json',b({'blocks':blocks})+b'\n');put(D/'visual-map.json',b(mapping)+b'\n');out={'input_sha256':sha(raw),'image_manifest_sha256':sha((P/'images.json').read_bytes()),'visual_manifest_sha256':sha((V/'manifest.json').read_bytes()),'audit_sha256':sha(audit),'scorer_sha256':sha((Path(__file__).parent/'src/bin/cogent-independent-score.rs').read_bytes()),'identity_sha256':sha(identity),'source_summary_sha256':sha((source/'summary.json').read_bytes()),'counts':{'roots':96,'local_arms':5,'local_requests':480,'visual_blocks':12},'scope':'source-only descriptive; upstream parent independence and competent matched comparator unqualified'};put(P/'manifest.json',b(out)+b'\n');print(json.dumps({**out,'manifest_sha256':sha((P/'manifest.json').read_bytes())},sort_keys=True))
