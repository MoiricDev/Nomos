#!/usr/bin/env python3
"""Independently hash installed catalog files against their import manifests."""
import hashlib
import json
from pathlib import Path
import sys

catalog = Path('experiments/public-models/catalog.json')
root = Path('/data/violet/public-models/baselines')
def sha(path):
    h = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(4 * 1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()

def identities(path):
    s = hashlib.sha256(); g = hashlib.sha1()
    g.update(f'blob {path.stat().st_size}\0'.encode())
    with path.open('rb') as f:
        for block in iter(lambda: f.read(4 * 1024 * 1024), b''):
            s.update(block); g.update(block)
    return s.hexdigest(), g.hexdigest()

c = json.loads(catalog.read_text())
rows = []
for b in c['bundles']:
    directory = root / b['id'] / b['revision']
    manifest = directory / 'violet-import.json'
    row = {'id': b['id'], 'revision': b['revision'], 'manifest_sha256': sha(manifest), 'files': []}
    recorded = json.loads(manifest.read_text())['sha256']
    for item in b['files']:
        name = item['path']; path = directory / name
        actual, blob = identities(path) if path.is_file() else (None, None)
        upstream = (actual == item['sha256'] if 'sha256' in item else blob == item['git_blob']) if actual else False
        row['files'].append({'path': name, 'sha256': actual, 'manifest_match': actual is not None and actual == recorded.get(name), 'catalog_match': upstream and path.stat().st_size == item['bytes']})
    row['manifest_files_match_catalog'] = set(recorded) == {x['path'] for x in b['files']}
    rows.append(row)
result = {'base_revision': '07d5a41a7e1fa1e21b131a2079f2f91b0dd9905d', 'catalog_sha256': sha(catalog), 'bundles': rows}
Path(sys.argv[1]).write_text(json.dumps(result, indent=2) + '\n')
if not all(r['manifest_files_match_catalog'] and all(f['manifest_match'] and f['catalog_match'] for f in r['files']) for r in rows):
    sys.exit(1)
