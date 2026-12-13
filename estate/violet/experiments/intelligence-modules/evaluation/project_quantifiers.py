#!/usr/bin/env python3
"""Freeze hand-built Rust-flavored logical controls, not Rust Reference claims."""
import hashlib,json
from pathlib import Path
root=Path('/data/violet/public-models/module-survey-01')
cases=[
('all','A hypothetical Rust validation function accepts a batch only when all entries are ready. In a batch of three entries, ready states true, true, false cause rejection. States true, true, true cause acceptance.'),
('some','A hypothetical Rust validation function accepts a batch only when at least one entry is ready. In a batch of three entries, ready states true, true, false cause acceptance. States false, false, false cause rejection.'),
('at-least-one','A hypothetical Rust validation function accepts a batch when at least one entry is ready. A batch with exactly one ready entry is accepted. A batch with two ready entries is also accepted.'),
('exactly-one','A hypothetical Rust validation function accepts a batch when exactly one entry is ready. A batch with exactly one ready entry is accepted. A batch with two ready entries is rejected.'),
('none','A hypothetical Rust validation function accepts a batch when none of its entries are ready. A batch with zero ready entries is accepted. A batch with one ready entry is rejected.'),
('not-all','A hypothetical Rust validation function accepts a batch when not all entries are ready. A batch with zero ready entries is accepted. A batch with one ready and one unready entry is also accepted; a batch with both entries ready is rejected.')]
# Each pair has a discriminating truth-table witness: 110, 110, 10.
checks=[(all((1,1,0)),any((1,1,0))), (sum((1,1,0))>=1,sum((1,1,0))==1), (not any((1,0)),not all((1,0)))]
assert checks == [(False,True),(True,False),(False,True)]
rows=[{'id':'quantifier-'+id,'case':{'kind':'article','text':txt}} for id,txt in cases]
p=root/'public/rust-quantifiers-6.jsonl';p.write_text(''.join(json.dumps(x,separators=(',',':'))+'\n' for x in rows));print(p,hashlib.sha256(p.read_bytes()).hexdigest())
