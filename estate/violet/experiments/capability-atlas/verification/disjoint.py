#!/usr/bin/env python3
"""Check structured source-case identity and content separation from X-26."""
import hashlib,json,sys
from pathlib import Path
previous=Path('/data/violet/public-models/module-survey-01/puzzles'); current=Path('/data/violet/public-models/capability-atlas-01/structured/fixture-01')
result={}
for task in ('sudoku','graph','maze_unique','maze_hard','pencil'):
 old=previous/f'{task}.cases.jsonl'; new=current/f'{task}.cases.jsonl'
 oldrows=[json.loads(s) for s in old.read_text().splitlines()]; newrows=[json.loads(s) for s in new.read_text().splitlines()]
 if task in ('sudoku','graph','maze_unique'):
  pairs=[json.loads(s) for s in (current/f'{task}.cram.pairs.jsonl').read_text().splitlines()]
  newrows=[{'id':v['id'],'case':v['case']['puzzle']} for v in pairs[16:]]
 norm=lambda v:json.dumps(v,sort_keys=True,separators=(',',':'))
 oldids={v['id'] for v in oldrows}; oldcases={norm(v['case']) for v in oldrows}
 ids=[v['id'] for v in newrows]; cases=[norm(v['case']) for v in newrows]
 assert len(ids)==len(set(ids)) and len(cases)==len(set(cases)) and not oldids.intersection(ids) and not oldcases.intersection(cases)
 result[task]={'previous_n':len(oldrows),'fresh_n':len(newrows),'previous_sha256':hashlib.sha256(old.read_bytes()).hexdigest(),'fresh_file_sha256':hashlib.sha256((current/(f'{task}.cram.pairs.jsonl' if len(newrows)==16 else f'{task}.cases.jsonl')).read_bytes()).hexdigest(),'id_overlap':0,'board_overlap':0}
Path(sys.argv[1]).write_text(json.dumps(result,indent=2)+'\n')
