#!/usr/bin/env python3
"""Independent invoke-many boundary checks using a deterministic mock launcher."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def dump(path, rows):
    path.write_text(''.join(json.dumps(row) + '\n' for row in rows))


def mock():
    mode, marker, cases, output = sys.argv[2:]
    Path(marker).write_text(Path(marker).read_text() + 'launch\n' if Path(marker).exists() else 'launch\n')
    rows = [json.loads(line) for line in Path(cases).read_text().splitlines()]
    result = [{'id': r['id'], 'prediction': {'kind': 'story', 'text': str(r['case']['seed'])}} for r in reversed(rows)]
    if mode == 'duplicate': result[-1]['id'] = result[0]['id']
    if mode == 'missing': result.pop()
    if mode == 'foreign': result[-1]['id'] = 'foreign'
    if mode == 'badtype': result[-1]['prediction'] = {'kind': 'summary', 'text': 'bad'}
    if mode == 'fail': sys.exit(3)
    Path(output).mkdir()
    dump(Path(output) / 'predictions.jsonl', result)


def main():
    binary = str(Path(sys.argv[1]).resolve(strict=True))
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        a, b, bad, empty, marker = [root / x for x in ('a', 'b', 'bad', 'empty', 'marker')]
        req = lambda i: {'id': i, 'case': {'kind': 'story_seed', 'seed': 42}}
        dump(a, [req('a'), req('b')]); dump(b, [req('c')]); dump(bad, [req('a')]); dump(empty, [])
        script = str(Path(__file__).resolve())
        def run(name, shards, mode='ok', module='ncm-tinystories'):
            directory = root / name
            cmd = [binary, 'invoke-many', module, str(directory), *map(str, shards), '--', sys.executable, script, '--mock', mode, str(marker)]
            return subprocess.run(cmd, capture_output=True, text=True), directory
        res, d = run('good', [a, b])
        assert res.returncode == 0, res.stderr
        assert json.loads(res.stdout) == {'module': 'ncm-tinystories', 'validated': 3}
        assert [r['id'] for r in map(json.loads, (d / 'predictions.jsonl').read_text().splitlines())] == ['a', 'b', 'c']
        assert json.loads((d / 'shards.json').read_text()) == [
            {'path': str(a), 'first_row': 0, 'rows': 2}, {'path': str(b), 'first_row': 2, 'rows': 1}]
        assert [r['id'] for r in map(json.loads, (d / 'requests.jsonl').read_text().splitlines())] == ['a', 'b', 'c']
        assert marker.read_text().splitlines() == ['launch']
        for name, shards, module in [('duplicate-ids', [a, bad], 'ncm-tinystories'), ('empty-shard', [a, empty], 'ncm-tinystories'), ('unsupported', [a, b], 'ncm-xsum')]:
            before = marker.read_text()
            res, d = run(name, shards, module=module)
            assert res.returncode != 0 and not d.exists() and marker.read_text() == before, (name, res.stderr)
        for mode in ('duplicate', 'missing', 'foreign', 'badtype', 'fail'):
            before = marker.read_text().count('launch')
            res, d = run(mode, [a, b], mode)
            assert res.returncode != 0 and not (d / 'predictions.jsonl').exists(), (mode, res.stderr)
            assert marker.read_text().count('launch') == before + 1
        before = marker.read_text()
        res, _ = run('good', [a, b])
        assert res.returncode != 0 and marker.read_text() == before
        print(json.dumps({'status': 'passed', 'checks': ['global ordering', 'one launch', 'shard layout', 'duplicate inputs', 'empty shard', 'allowlist', 'duplicate reply', 'missing reply', 'foreign reply', 'wrong type', 'launcher failure', 'existing directory']}))


if __name__ == '__main__':
    mock() if len(sys.argv) > 1 and sys.argv[1] == '--mock' else main()
