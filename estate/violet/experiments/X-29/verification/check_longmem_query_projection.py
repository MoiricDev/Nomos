#!/usr/bin/env python3
"""Verify candidate-visible queries against the frozen answer-free custody release."""
import hashlib,json
from pathlib import Path
B=Path('/data/violet/x29-runs/h3');P=B/'longmem-sealed-60';raw=(B/'source-release-v1/longmemeval.jsonl').read_bytes();assert hashlib.sha256(raw).hexdigest()=='07e66b380b70142fabcfac9b9635bb839a3685aaa2754397ea2e03b23d615914';source={x['id']:x for x in map(json.loads,raw.splitlines())};routing=json.loads((P/'root-routing.json').read_bytes());assert len(routing)==len(source)==60 and set(routing.values())==set(source);count=0
for root,rid in routing.items():
 query=json.loads((P/'pages'/root/'query.json').read_bytes());assert set(query)=={'question'} and query['question']==source[rid]['question'] and 'question_date' in source[rid];count+=1
print(json.dumps({'verified_queries':count,'candidate_fields':['question'],'source_includes_separate_question_date':True,'scope':'all query bytes semantically match custody projection; date is omitted'},sort_keys=True))
