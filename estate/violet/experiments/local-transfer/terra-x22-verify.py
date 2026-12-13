#!/usr/bin/env python3
"""Independently compare four public MultiPL-E records and replay frozen controls."""
import hashlib, json, re, subprocess, tempfile
from pathlib import Path
import duckdb

raw = Path('/data/violet/local-transfer.LpIhb1TU/raw/mp.parquet')
run = Path('/data/violet/x22-multi.Fr7hUTWz')
hash_bytes = lambda b: hashlib.sha256(b).hexdigest()
assert hash_bytes(raw.read_bytes()) == '92dba15e4da4deb4dbae5e15ce1712c95ec5a63c3ead69886271470309d9d314'
db = duckdb.connect(config={'autoload_known_extensions':'false','autoinstall_known_extensions':'false'})
rows = db.execute('SELECT name,prompt,tests FROM read_parquet(?)', [str(raw)]).fetchall()
parsed = sorted((int(m.group(1)), n, p, t) for n,p,t in rows if (m := re.fullmatch(r'HumanEval_(\d+)_.*', n)))
assert len(parsed) == 156 and len({i for i, *_ in parsed}) == 156
selected = [r for r in parsed if r[0] != 0][:4]
assert [r[0] for r in selected] == [1,2,3,4]
manifest = json.loads((run/'staged/manifest.json').read_text())
assert [r[1] for r in selected] == [r['id'] for r in manifest['selection']]
expected = {'pass':'OK','test_failure':'Exception','compile_error':'SyntaxError','runtime_timeout':'Timeout'}
with tempfile.TemporaryDirectory(prefix='terra-x22-verify-') as tmp:
    tmp=Path(tmp)
    for number, name, prompt, tests in selected:
        p,t=prompt.encode(),tests.encode()
        assert (run/'staged/candidate'/f'{name}.rs').read_bytes()==p
        assert (run/'staged/grader'/f'{name}.tests').read_bytes()==t
        entry=manifest['selection'][number-1]
        assert (entry['prompt_sha256'],entry['tests_sha256'])==(hash_bytes(p),hash_bytes(t))
        for label, upstream_status in expected.items():
            folder=run/'results'/name/label
            program=(folder/'program.rs').read_bytes()
            assert program.startswith(p) and program.endswith(t)
            body=program[len(p):len(program)-len(t)]
            source=tmp/'source.rs'; executable=tmp/'program'; source.write_bytes(p+body+t)
            build=subprocess.run(['rustc',str(source),'-o',str(executable)],capture_output=True,timeout=15)
            if build.returncode:
                actual='SyntaxError'
            else:
                try:
                    execution=subprocess.run([str(executable)],capture_output=True,timeout=1)
                    actual='OK' if execution.returncode==0 else 'Exception'
                except subprocess.TimeoutExpired:
                    actual='Timeout'
                executable.unlink()
            upstream=json.loads((folder/'upstream.json').read_text())['status']
            assert actual==upstream==upstream_status,(name,label,actual,upstream)
            print(name,label,actual,flush=True)
print('duckdb',duckdb.__version__,'source rows',len(parsed),'independent classifications',len(selected)*len(expected))
