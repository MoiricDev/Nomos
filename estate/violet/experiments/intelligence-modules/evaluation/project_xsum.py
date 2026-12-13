#!/usr/bin/env python3
"""Freeze the first 16 rows of the pinned XSum test parquet."""
import hashlib
import json
from pathlib import Path
import pyarrow.parquet as pq

root = Path('/data/violet/public-models/module-survey-01')
source = root / 'grader-private/xsum-test.parquet'
rows = pq.read_table(source, columns=['id', 'document', 'summary']).slice(0, 16).to_pylist()
assert len(rows) == 16 and len({row['id'] for row in rows}) == 16
for path, records in [
    (root / 'public/xsum-16.jsonl', [{'id': r['id'], 'case': {'kind': 'article', 'text': r['document']}} for r in rows]),
    (root / 'grader-private/xsum-16-references.jsonl', [{'id': r['id'], 'summary': r['summary']} for r in rows]),
]:
    path.write_text(''.join(json.dumps(r, ensure_ascii=False, separators=(',', ':')) + '\n' for r in records), encoding='utf-8')
    print(path, hashlib.sha256(path.read_bytes()).hexdigest())
print(source, hashlib.sha256(source.read_bytes()).hexdigest())
