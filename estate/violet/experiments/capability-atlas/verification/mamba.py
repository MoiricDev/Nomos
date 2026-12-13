#!/usr/bin/env python3
"""Check separately staged Mamba against the pinned Hub metadata response."""
import hashlib, json, sys
from pathlib import Path
root = Path('/data/violet/public-models/module-survey-01/other/mamba-1e76775f')
api = Path('/data/violet/public-models/capability-atlas-01/verification/mamba-upstream.json')
meta = json.loads(api.read_text())
assert meta['sha'] == '1e76775f628fbf1350fbe4dbb3d971ba64af25a1'
rows = []
for entry in meta['siblings']:
    path = root / entry['rfilename']
    if not path.is_file(): continue
    h = hashlib.sha256(); g = hashlib.sha1()
    g.update(f'blob {path.stat().st_size}\0'.encode())
    with path.open('rb') as f:
        for block in iter(lambda: f.read(4*1024*1024), b''):
            h.update(block); g.update(block)
    expected = entry.get('lfs', {}).get('sha256')
    ok = path.stat().st_size == entry['size'] and (h.hexdigest() == expected if expected else g.hexdigest() == entry['blobId'])
    rows.append({'path': path.name, 'sha256': h.hexdigest(), 'catalog_match': ok})
result = {'upstream_metadata_sha256': hashlib.sha256(api.read_bytes()).hexdigest(), 'revision': meta['sha'], 'files': rows}
Path(sys.argv[1]).write_text(json.dumps(result, indent=2)+'\n')
if len(rows) != 5 or not all(x['catalog_match'] for x in rows): sys.exit(1)
