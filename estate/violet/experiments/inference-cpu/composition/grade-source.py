#!/usr/bin/env python3
"""Independently bind held-out native grader tasks to the original public Parquet."""
from hashlib import sha256
import json
from pathlib import Path
import duckdb

root = Path('/data/violet/composite-v1/transfer')
raw = root / 'raw/humanevalpack-rust.parquet'
key = Path('/data/violet/public-models/rust-tune-01/fixtures/grader/key.jsonl')
digest = lambda path: sha256(path.read_bytes()).hexdigest()
assert digest(raw) == '02570ed6a11d8801d26a9aae0db87cdc0fc6f4a7eb68adb3a9e37fb4f752da57'
assert digest(key) == '8ef11eed6239101e5fd4538f0b4ea01307e99e79804e2136acff52176c4db86e'
records = duckdb.connect().execute('SELECT task_id, prompt, buggy_solution, canonical_solution, test, entry_point FROM read_parquet(?)', [str(raw)]).fetchall()
source = {row[0]: row for row in records}
assert len(records) == len(source) == 164 and set(source) == {f'Rust/{i}' for i in range(164)}
held = [json.loads(line)['case'] for line in key.read_text().splitlines()]
assert len(held) == 37 and len({item['id'] for item in held}) == 37
for item in held:
    task = item['task']
    _, prompt, buggy, canonical, tests, entry = source[item['id']]
    assert (task['original_id'], task['prefix'], task['buggy'], task['reference'], task['tests']) == (item['id'], prompt, buggy, canonical, tests)
print(json.dumps({'status': 'passed', 'raw_sha256': digest(raw), 'key_sha256': digest(key), 'source_rows': len(source), 'joined_heldout_rows': len(held), 'duckdb_version': duckdb.__version__, 'audit_sha256': digest(Path(__file__))}, indent=2))
