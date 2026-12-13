#!/usr/bin/env python3
"""Verify public graph identity and training projection; print aggregate evidence only."""
import hashlib
import json
from pathlib import Path
import sys

def check(directory):
    directory = Path(directory)
    total = {}
    for split in ('train','development'):
        plan = json.loads((directory / (split+'-plan.json')).read_text())
        rows = [json.loads(line) for line in (directory / (split+'-public.jsonl')).read_text().splitlines()]
        cases = {}
        for row in rows:
            raw = json.dumps(row['case'],sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()
            expected = 'opaque-' + hashlib.sha256(raw).hexdigest()
            if row['id'] != expected or expected in cases:
                raise ValueError('public identity mismatch')
            cases[expected] = row['case']
        labels = {}
        for root in plan['roots']:
            ids = sorted(q['id'] for q in root['queries'])
            rootid = 'opaque-root-' + hashlib.sha256(''.join(ids).encode()).hexdigest()
            if len(ids) != 2 or rootid != root['root_id']:
                raise ValueError('root identity mismatch')
            for q in root['queries']:
                if q['id'] not in cases or q['id'] in labels:
                    raise ValueError('projection membership mismatch')
                labels[q['id']] = q['reachable']
        if set(cases) != set(labels):
            raise ValueError('projection incomplete')
        if split == 'train':
            training = json.loads((directory/'train.json').read_text())
            if len(training) != len(plan['roots']):
                raise ValueError('training count mismatch')
            for pair,root in zip(training,plan['roots']):
                if len(pair) != 2:
                    raise ValueError('training pair length')
                for item,q in zip(pair,root['queries']):
                    if item['case'] != cases[q['id']] or item['reachable'] != q['reachable']:
                        raise ValueError('training projection or label mismatch')
        total[split] = {'roots':len(plan['roots']),'cases':len(cases)}
    total['sha256'] = {p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(directory.iterdir()) if p.is_file()}
    return total

if __name__ == '__main__':
    print(json.dumps(check(sys.argv[1]),sort_keys=True))
