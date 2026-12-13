#!/usr/bin/env python3
"""Score frozen visual blocks; never promote partial outputs as primary."""
import collections,hashlib,json,sys
from pathlib import Path
B=Path('/data/violet/x29-runs');S=B/'visual-control/cogent-source-release-v1';R=B/'visual-control/descriptive-96-v1';D=B/'custody/cogent-delivery-v1';sha=lambda b:hashlib.sha256(b).hexdigest();manifest=Path(sys.argv[1]).read_bytes();assert sha(manifest)==sys.argv[2];metadata=json.loads(manifest);assert len(metadata['blocks'])==12;block_meta={x['block']:x for x in metadata['blocks']};assert len(block_meta)==12
transport=(S/'manifest.json').read_bytes();assert sha(transport)=='4d81e6b37033e79f70380f4334d8841a65d509308fffe15b3664f2dd6db9dcf2';blocks=json.loads(transport)['blocks'];assert len(blocks)==12;mapping=json.loads((D/'visual-map.json').read_bytes());truth={x['id']:x['case'] for x in json.loads((B/'custody/cogent-source-census-v1/private/answers-roots.json').read_bytes())};priorbytes=(B/'visual-control/dev/prior.json').read_bytes();assert sha(priorbytes)=='9036000e81aa24c649c7a0345e0c36b8af712b013cb8d009e6c8a3013e4822d1';prior=json.loads(priorbytes);vocab=set(prior['answer_vocabulary']);prior_counts=collections.defaultdict(lambda:[0,0]);norm=lambda x:x.strip().casefold().removesuffix('.');out={name:collections.defaultdict(lambda:[0,0,0,0]) for name in ('primary','supplementary')};partial=0;allids=set();hashes={}
for b in blocks:
 name=b['id'];source=S/name;casebytes=(source/'cases.jsonl').read_bytes();assert sha(casebytes)==b['cases_sha256'];cases=[json.loads(x) for x in casebytes.splitlines()];assert len(cases)==8;ids=[x['id'] for x in cases];assert ids==[f'case-{j:02}' for j in range(8)];run=R/'blocks'/name;receiptbytes=(R/(name+'.worker.json')).read_bytes();receipt=json.loads(receiptbytes);meta=block_meta[name];assert sha(receiptbytes)==meta['worker_receipt_sha256'];promoted=run/'predictions.jsonl';primary=receipt['status']=='passed' and meta['status']=='completed' and promoted.exists();partialfile=run/'candidate.stdout';raw=(promoted if primary else partialfile).read_bytes() if (primary or partialfile.exists()) else b'';hashes[name]=sha(raw);assert (not partialfile.exists() and 'raw_candidate_output_sha256' not in meta) or sha(partialfile.read_bytes())==meta['raw_candidate_output_sha256'];assert not primary or (sha(raw)==meta['predictions_sha256'] and meta['returned_decisions']==8);assert primary or meta['status']=='attempted_incomplete'
 if primary:assert raw.endswith(b'\n');complete=raw
 elif receipt.get('worker_exit')==124:complete=raw[:raw.rfind(b'\n')+1]
 else:complete=b''
 rows=[json.loads(x) for x in complete.splitlines()];assert len(rows)<=8 and [x['id'] for x in rows]==ids[:len(rows)]
 if primary:assert len(rows)==8 and sha(raw)==sha((run/'candidate.stdout').read_bytes())
 else:partial+=len(rows)
 for i,x in enumerate(cases):
  assert set(x)=={'id','question','image_sha256'};sourceid=mapping[name+'/'+x['id']];assert sourceid not in allids;allids.add(sourceid);t=truth[sourceid];assert t['text']==x['question'];
  for group in ('all',t['split'],t['split']+'/'+t['focus']['shape']):
   z=prior_counts[group];z[0]+=1;z[1]+=norm(prior['answer'])==norm(t['answer'])
  image=(source/(x['id']+'.png')).read_bytes();assert sha(image)==x['image_sha256'];r=rows[i] if i<len(rows) else None
  if r is not None:
   required={'id','completion','image_bytes','image_sha256','image_size','pixel_shape','pixel_tensor_sha256','question_sha256','generated_tokens','input_tokens','image_tokens','case_wall_ns','peak_rss_kib','request_utf8_bytes'};assert set(r)==required and r['question_sha256']==sha(x['question'].encode()) and r['image_sha256']==x['image_sha256'] and r['image_bytes']==len(image) and r['image_size']==[480,320] and len(r['pixel_tensor_sha256'])==64 and all(c in '0123456789abcdef' for c in r['pixel_tensor_sha256']) and isinstance(r['completion'],str) and all(type(r[k]) is int and r[k]>=0 for k in ('generated_tokens','input_tokens','image_tokens','case_wall_ns','peak_rss_kib','request_utf8_bytes'))
  for panel,available in [('primary',primary and r is not None),('supplementary',r is not None)]:
   val=norm(r['completion']) if available else '';valid=available and val in vocab;correct=valid and val==norm(t['answer']);
   for group in ('all',t['split'],t['split']+'/'+t['focus']['shape']):
    z=out[panel][group];z[0]+=1;z[1]+=available;z[2]+=valid;z[3]+=correct
assert len(allids)==96
print(json.dumps({'panels':{k:dict(sorted(v.items())) for k,v in out.items()},'counts_order':'enrolled, delivered, vocabulary_valid, exact','always_prior_counts_enrolled_exact':dict(sorted(prior_counts.items())),'supplementary_partial_rows':partial,'block_output_sha256':hashes,'scope':'SmolVLM unqualified descriptive; primary timeout block unavailable; supplementary complete bound rows retain original denominator'},sort_keys=True,indent=2))
