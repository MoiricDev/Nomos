#!/usr/bin/env python3
"""Candidate-blind conservative question-only screen; no labels or question date."""
import hashlib,json,os,re
from pathlib import Path
src=Path('/data/violet/x29-runs/h3/source/longmemeval_s_cleaned.json');raw=src.read_bytes();assert hashlib.sha256(raw).hexdigest()=='d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442';ids=json.loads(Path('/data/violet/x29-runs/custody/longmem-v1/private.json').read_bytes())['confirmation_ids'];rows={x['question_id']:x for x in json.loads(raw)};assert len(ids)==60
pat=re.compile(r'\b(yesterday|today|tomorrow|tonight|last\s+(?:week|month|year|monday|tuesday|wednesday|thursday|friday|saturday|sunday)|next\s+(?:week|month|year|monday|tuesday|wednesday|thursday|friday|saturday|sunday)|this\s+(?:week|month|year)|\d+\s+(?:days?|weeks?|months?|years?)\s+ago)\b',re.I)
flag=[]
for i,rid in enumerate(ids):
 r=rows[rid];q=r['question'];matches=[m.group() for m in pat.finditer(q)]
 if matches:flag.append({'index':i,'question':q,'relative_phrases':matches,'haystack_dates':r['haystack_dates'],'history':[[{'role':t['role'],'content':t['content']} for t in sess] for sess in r['haystack_sessions']]})
out=Path('/data/violet/x29-runs/custody/longmem-v1/relative-screen.json');raw=json.dumps({'screen':'conservative lexical candidates, not semantic adjudication','flags':flag},ensure_ascii=False,sort_keys=True).encode()+b'\n';fd=os.open(out,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
with os.fdopen(fd,'wb') as f:f.write(raw);f.flush();os.fsync(f.fileno())
print(json.dumps({'screened':len(ids),'lexically_flagged':len(flag),'sha256':hashlib.sha256(raw).hexdigest(),'scope':'question-only screen; no answers, question_date, outputs, or exclusions; semantic ambiguity not yet established'}))
