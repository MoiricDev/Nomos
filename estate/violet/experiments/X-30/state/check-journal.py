#!/usr/bin/env python3
"""Exercise the durable shell, including resume and rejecting a corrupted archive."""
import hashlib
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile


HOST = Path(__file__).with_name('journal.py')
BINARY = Path(sys.argv[1]).resolve()


def call(operation, database, *rows, error=None):
    result = subprocess.run(
        [sys.executable, '-B', str(HOST), operation, str(database), str(BINARY)], check=False,
        input=''.join(json.dumps(row) + '\n' for row in rows), text=True, capture_output=True,
    )
    if error is not None:
        assert result.returncode and error in result.stderr, result
        assert not result.stdout, result
        return None
    assert not result.returncode, result
    return [json.loads(line) for line in result.stdout.splitlines()]


def window(a, b, value, scope='observed'):
    return {
        'source': 'public-replay', 'start_ms': a, 'end_ms': b,
        'observations': [{'modality': 'audio', 'text': f'Checked reading was {value}.'}],
        'proposals': [{'entity': 'locké', 'predicate': 'position', 'value': value, 'scope': scope}],
    }


def review(key, snapshot, earlier=None, verifier='checker'):
    return {'id': key, 'observed_ms': snapshot['end_ms'], 'data': {
        'kind': 'review', 'proposal': snapshot['proposals'][0]['id'],
        'verifier': verifier, 'accepted': True,
        'evidence': [snapshot['observations'][0]['id']], 'supersedes': earlier,
    }}


def ask(database, at, max_bytes=4096):
    return call('query', database, {
        'entity': 'locké', 'predicate': 'position', 'scope': 'observed',
        'at_ms': at, 'max_bytes': max_bytes,
    })[0]


with tempfile.TemporaryDirectory() as temp:
    archive = Path(temp) / 'world.sqlite'
    start = window(0, 10, 'opened')
    old = call('ingest', archive, start)[0]
    assert old['proposals'][0]['status'] == 'proposed'
    assert ask(archive, 10)['status'] == 'unknown'
    old_review = review('verified-opening', old)
    first = call('append', archive, old_review)[0]
    assert call('append', archive, old_review)[0] == first
    assert call('ingest', archive, start)[0]['admission'] == 'duplicate'
    call('ingest', archive, window(0, 10, 'different'), error='retry conflicts')
    call('ingest', archive, window(11, 20, 'closed'), error='coverage')
    new = call('ingest', archive, window(10, 20, 'closed'))[0]
    correction = review('verified-closure', new, 'verified-opening')
    call('append', archive, {**correction, 'data': {**correction['data'], 'verifier': 'rival'}},
         error='authority')
    assert ask(archive, 20)['value'] == 'opened'
    archived = call('append', archive, correction)[0]
    assert archived['events'] == 6
    earlier = ask(archive, 15)
    later = ask(archive, 20)
    assert earlier['value'] == 'opened' and later['value'] == 'closed'
    assert later['support'][0]['observations'] == [new['observations'][0]['id']]
    assert ask(archive, 20, 64)['status'] == 'out_of_budget'
    events = call('export', archive)
    assert events == call('export', archive)
    assert [e['data']['kind'] for e in events] == ['observe', 'propose', 'review'] * 2

    objects = archive.with_name(archive.name + '.objects')
    stored = objects / old['object_sha256']
    source = stored.read_bytes()
    assert hashlib.sha256(source).hexdigest() == old['object_sha256']
    stored.write_bytes(b'different payload')
    call('export', archive, error='missing or corrupt observation')
    stored.write_bytes(source)
    with sqlite3.connect(archive) as connection:
        removed_window = connection.execute('SELECT * FROM windows WHERE seq=2').fetchone()
        connection.execute('DELETE FROM windows WHERE seq=2')
    call('export', archive, error='window index does not cover all source events')
    with sqlite3.connect(archive) as connection:
        connection.execute('INSERT INTO windows VALUES (?,?,?,?,?,?)', removed_window)
    assert events == call('export', archive)
    with sqlite3.connect(archive) as connection:
        connection.execute("DELETE FROM events WHERE id='verified-closure'")
    call('export', archive, error='journal head disagrees')

print('PASSED sealed proposals, receipts, duplicate replay, chronology, authority, restart, budget, and corruption.')
