#!/usr/bin/env python3
"""Independently grade frozen original V-JEPA paired clip outputs."""
import hashlib,json,sys
from pathlib import Path
B=Path('/data/violet/x29-runs');sha=lambda x:hashlib.sha256(x).hexdigest();raw=Path(sys.argv[1]).read_bytes();assert sha(raw)==sys.argv[2];manifest=json.loads(raw);assert len(manifest['clips'])==4 and manifest['source_revision']=='348d2ac5c3b208b0a61e55bfa3dcf589e88fb32e' and manifest['projection_sha256']=='a96c1a63996d844252ff48f81f7c359160d766143ae5758f5cfb3bcdfa463d28'
k=(B/'video-control/dev/keys.json').read_bytes();assert sha(k)=='f0bcecd2a3a3b6e5bd82c5efd6c86bbb0851ce3c9999b7395a16696cd7f268e4';keys={x['id']:x for x in json.loads(k)};p=(B/'vjepa-original/clips.json').read_bytes();assert sha(p)=='a96c1a63996d844252ff48f81f7c359160d766143ae5758f5cfb3bcdfa463d28';clips={x['id']:x for x in json.loads(p)};assert set(keys)==set(clips) and len(keys)==4;allrows={}
for item in manifest['clips']:
 for field in ('candidate_receipt','worker_receipt'):
  record=item[field];receipt=(B/'vjepa-original'/record['path']).read_bytes();assert sha(receipt)==record['sha256'];assert field!='worker_receipt' or json.loads(receipt)['status']=='passed'
 path=B/'vjepa-original'/item['predictions']['path'];assert path.name=='predictions.jsonl';data=path.read_bytes();assert sha(data)==item['predictions']['sha256'];rows=[json.loads(x) for x in data.splitlines()];assert len(rows)==2
 for x in rows:
  i=x['id'];mode=x['mode'];assert i in keys and mode in ('ordered','frame_7_repeated') and (i,mode) not in allrows and x['source_video_sha256']==keys[i]['video_sha256']==clips[i]['video_sha256'];pred=x['predicted'];assert len(pred)==len(set(pred))==5 and all(type(z)is int and 0<=z<174 for z in pred);frames=x['frame_indices'];assert len(frames)==2 and all(len(y)==16 for y in frames) and all(type(j)is int and 0<=j<clips[i]['decoded_frames'] for y in frames for j in y);assert len(x['pixel_sha256'])==6 and len(x['feature_sha256'])==3
  if mode=='frame_7_repeated':assert all(j==clips[i]['control_frame'] for y in frames for j in y)
  else:assert len({j for y in frames for j in y})>1 and all(all(y[j]<=y[j+1] for j in range(15)) for y in frames)
  allrows[i,mode]=x
stats={mode:{'n':0,'top1':0,'top5':0} for mode in ('ordered','frame_7_repeated')};pairs={'same_source':0,'same_anchor':0,'different_raw_frames':0,'different_transformed_pixels':0,'different_features':0}
for i,k in keys.items():
 a=allrows[i,'ordered'];b=allrows[i,'frame_7_repeated'];pairs['same_source']+=a['source_video_sha256']==b['source_video_sha256'];pairs['same_anchor']+=a['control_frame_sha256']==b['control_frame_sha256'];pairs['different_raw_frames']+=a['raw_frame_sha256']!=b['raw_frame_sha256'];pairs['different_transformed_pixels']+=a['pixel_sha256']!=b['pixel_sha256'];pairs['different_features']+=a['feature_sha256']!=b['feature_sha256']
 for mode in stats:
  z=stats[mode];x=allrows[i,mode];z['n']+=1;z['top1']+=x['predicted'][0]==k['label'];z['top5']+=k['label'] in x['predicted']
print(json.dumps({'counts':stats,'paired_digest_counts':pairs,'scope':'four public SSv2 development clips; repeated-frame intervention changes frame content and motion together; no independent encoder rerun'},sort_keys=True,indent=2))
