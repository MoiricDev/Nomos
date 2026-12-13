#!/usr/bin/env python3
"""Durable single-writer host for the Violet Sans-I/O world reducer."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile


SCHEMA = 1
ZERO = '0' * 64
MAX_WINDOW_ROWS = 64
MAX_ROW_BYTES = 256 * 1024
SCOPES = {'observed', 'explanation', 'assumption', 'hypothesis'}


def encode(value):
    return json.dumps(value, ensure_ascii=False, allow_nan=False, sort_keys=True,
                      separators=(',', ':')).encode()


def digest(value):
    return hashlib.sha256(value).hexdigest()


def strict_json(raw):
    def object_pairs(pairs):
        result = dict(pairs)
        if len(result) != len(pairs):
            raise ValueError('duplicate JSON member')
        return result

    def nonfinite(value):
        raise ValueError(f'nonfinite JSON: {value}')

    return json.loads(raw, object_pairs_hook=object_pairs, parse_constant=nonfinite)


def rows(stream):
    while line := stream.readline(MAX_ROW_BYTES + 1):
        if len(line) > MAX_ROW_BYTES:
            raise ValueError('input row exceeds 256 KiB')
        yield strict_json(line)


def check_keys(value, required, optional=()):
    if not isinstance(value, dict) or not set(required) <= value.keys():
        raise ValueError('object missing required fields')
    if not value.keys() <= set(required) | set(optional):
        raise ValueError('object has unexpected fields')


@contextmanager
def open_core(path):
    with subprocess.Popen([str(path.resolve(strict=True))], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as process:
        def call(request):
            process.stdin.write(encode(request) + b'\n')
            process.stdin.flush()
            reply = strict_json(process.stdout.readline(MAX_ROW_BYTES + 1))
            if 'error' in reply:
                raise ValueError(reply['error'])
            return reply

        try:
            yield call
        finally:
            process.stdin.close()
            process.stdout.close()
        if process.wait() != 0:
            raise ValueError('world reducer exited unsuccessfully')


def sync_dir(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def store_blob(root, body):
    sha = digest(body)
    path = root / sha
    if path.is_symlink():
        raise ValueError('content-addressed object must not be a symlink')
    if path.is_file():
        if path.read_bytes() != body:
            raise ValueError('content-addressed object disagrees with supplied bytes')
        return sha
    with tempfile.NamedTemporaryFile(dir=root, prefix='.stage-', delete=False) as temp:
        temporary = Path(temp.name)
        try:
            temp.write(body)
            temp.flush()
            os.fsync(temp.fileno())
            # Link exclusively so durable bytes already referenced by events cannot be replaced.
            os.link(temporary, path)
            sync_dir(root)
        finally:
            temporary.unlink()
    return sha


def ref_path(root, sha):
    if len(sha) != 64 or any(c not in '0123456789abcdef' for c in sha):
        raise ValueError('malformed object digest')
    return root / sha


@contextmanager
def open_journal(path, writable):
    if not writable:
        # Existing archives are never initialized or mutated by a read operation.
        connection = sqlite3.connect(path.resolve(strict=True).as_uri() + '?mode=ro',
                                     uri=True, timeout=5)
        try:
            connection.execute('BEGIN')
            if connection.execute('PRAGMA user_version').fetchone()[0] != SCHEMA:
                raise ValueError('unsupported journal version')
            yield connection
        finally:
            connection.close()
        return
    connection = sqlite3.connect(path, timeout=5)
    try:
        def admitted_version():
            version = connection.execute('PRAGMA user_version').fetchone()[0]
            if version == SCHEMA:
                if connection.execute(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND "
                    "name IN ('events','windows','journal_head')"
                ).fetchone()[0] != 3:
                    raise ValueError('database is not a Violet world journal')
            elif version != 0:
                raise ValueError('unsupported journal version')
            elif connection.execute(
                "SELECT 1 FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'"
            ).fetchone():
                raise ValueError('refuse to initialize an unrelated database')
            return version

        admitted_version()
        connection.execute('PRAGMA journal_mode=WAL')
        connection.execute('PRAGMA synchronous=FULL')
        connection.execute('BEGIN IMMEDIATE')
        if admitted_version() == 0:
            connection.execute('''CREATE TABLE events(
                seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE,
                payload BLOB NOT NULL, chain TEXT NOT NULL)''')
            connection.execute('''CREATE TABLE windows(
                seq INTEGER PRIMARY KEY, source TEXT NOT NULL, start_ms INTEGER NOT NULL,
                end_ms INTEGER NOT NULL, digest TEXT NOT NULL, event_end INTEGER NOT NULL,
                UNIQUE(source,start_ms))''')
            connection.execute('''CREATE TABLE journal_head(
                singleton INTEGER PRIMARY KEY CHECK(singleton=1),
                events INTEGER NOT NULL, digest TEXT NOT NULL)''')
            connection.execute('INSERT INTO journal_head VALUES (1,0,?)', (ZERO,))
            connection.execute(f'PRAGMA user_version={SCHEMA}')
        yield connection
        connection.commit()
    finally:
        connection.close()


def replay(connection, core, objects):
    seq, head, checked_objects = 0, ZERO, set()
    source_events = 0
    for row_seq, event_id, payload, chain in connection.execute(
        'SELECT seq,id,payload,chain FROM events ORDER BY seq'
    ):
        seq += 1
        if row_seq != seq or digest(bytes.fromhex(head) + payload) != chain:
            raise ValueError(f'journal chain mismatch at event {row_seq}')
        event = strict_json(payload)
        if encode(event) != payload or event.get('id') != event_id:
            raise ValueError(f'event encoding or ID mismatch at event {row_seq}')
        kind = event['data']['kind']
        if kind in ('observe', 'propose'):
            source_events += 1
        if kind == 'observe':
            sha = event['data']['span']['object_sha256']
            if sha not in checked_objects:
                obj = ref_path(objects, sha)
                if obj.is_symlink() or not obj.is_file() or digest(obj.read_bytes()) != sha:
                    raise ValueError(f'missing or corrupt observation at event {row_seq}')
                checked_objects.add(sha)
        if core({'command': 'event', 'event': event})['admission'] != 'appended':
            raise ValueError('duplicate ID in persisted history')
        head = chain
    if connection.execute('SELECT events,digest FROM journal_head').fetchall() != [(seq, head)]:
        raise ValueError('journal head disagrees with replay')
    current = 0
    previous_event_end = 0
    indexed_events = 0
    window_source, previous_end = None, 0
    for wseq, source, start, end, sha, event_end in connection.execute(
        'SELECT seq,source,start_ms,end_ms,digest,event_end FROM windows ORDER BY seq'
    ):
        current += 1
        if (wseq != current or not 1 <= event_end <= seq or start != previous_end
                or not 0 <= start < end or window_source not in (None, source)):
            raise ValueError('invalid window index')
        window_path = ref_path(objects, sha)
        if window_path.is_symlink():
            raise ValueError('source window must not be a symlink')
        body = window_path.read_bytes()
        if digest(body) != sha:
            raise ValueError('missing or corrupt source window')
        window = strict_json(body)
        if (source, start, end) != (window['source'], window['start_ms'], window['end_ms']):
            raise ValueError('window index disagrees with stored source')
        expected = make_events(window, sha)
        # Reviews may be appended between windows. Window event ranges are
        # identified by their end and number of original observation/proposal rows.
        lower = event_end - len(expected)
        if lower < previous_event_end:
            raise ValueError('window event ranges overlap')
        actual = connection.execute(
            'SELECT payload FROM events WHERE seq>? AND seq<=? ORDER BY seq', (lower, event_end)
        )
        if [row[0] for row in actual] != [encode(event) for event in expected]:
            raise ValueError('window index points at different stored events')
        indexed_events += len(expected)
        window_source, previous_end, previous_event_end = source, end, event_end
    if indexed_events != source_events:
        raise ValueError('window index does not cover all source events')
    return seq, head


def append(connection, core, seq, head, event):
    outcome = core({'command': 'event', 'event': event})['admission']
    if outcome == 'duplicate':
        return seq, head
    if outcome != 'appended':
        raise ValueError('unrecognized world admission')
    payload = encode(event)
    head = digest(bytes.fromhex(head) + payload)
    seq += 1
    connection.execute('INSERT INTO events VALUES (?,?,?,?)', (seq, event['id'], payload, head))
    connection.execute('UPDATE journal_head SET events=?,digest=? WHERE singleton=1', (seq, head))
    return seq, head


def make_events(window, sha):
    check_keys(window, {'source', 'start_ms', 'end_ms', 'observations', 'proposals'})
    source, start, end = (window[key] for key in ('source', 'start_ms', 'end_ms'))
    if (not isinstance(source, str) or type(start) is not int or type(end) is not int
            or not 0 <= start < end <= 2**63 - 1):
        raise ValueError('invalid video source or window clock')
    prefix = f'w-{digest(encode([source, start, end]))}'
    observations, proposals = window['observations'], window['proposals']
    if (not isinstance(observations, list) or not 1 <= len(observations) <= 16
            or not isinstance(proposals, list) or len(proposals) > MAX_WINDOW_ROWS):
        raise ValueError('window exceeds observation or proposal count limits')
    span = {'source': source, 'start_ms': start, 'end_ms': end, 'object_sha256': sha}
    events = []
    for index, row in enumerate(observations):
        check_keys(row, {'modality', 'text'})
        events.append({'id': f'{prefix}.o{index}', 'observed_ms': end,
                       'data': {'kind': 'observe', 'span': span, **row}})
    for index, row in enumerate(proposals):
        check_keys(row, {'entity', 'predicate', 'value', 'scope'}, {'evidence'})
        indices = row.get('evidence', list(range(len(observations))))
        if (not isinstance(indices, list) or not indices
                or any(type(i) is not int or not 0 <= i < len(observations) for i in indices)):
            raise ValueError('proposal evidence must select at least one observation')
        claim = {key: row[key] for key in ('entity', 'predicate', 'value', 'scope')}
        if not isinstance(claim['scope'], str) or claim['scope'] not in SCOPES:
            raise ValueError('invalid scope')
        events.append({'id': f'{prefix}.p{index}', 'observed_ms': end,
                       'data': {'kind': 'propose', 'claim': {**claim, 'effective_ms': end},
                                'evidence': [events[i]['id'] for i in indices]}})
    return events


def timeline(window, sha, events, admission):
    return {'source': window['source'], 'start_ms': window['start_ms'], 'end_ms': window['end_ms'],
            'object_sha256': sha, 'admission': admission,
            'observations': [{'id': e['id'], **e['data']} for e in events
                             if e['data']['kind'] == 'observe'],
            'proposals': [{'id': e['id'], **e['data'], 'status': 'proposed'} for e in events
                          if e['data']['kind'] == 'propose']}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('command', choices=('ingest', 'append', 'query', 'export'))
    parser.add_argument('database', type=Path)
    parser.add_argument('binary', type=Path)
    args = parser.parse_args(argv)
    os.umask(0o077)
    writable = args.command in ('ingest', 'append')
    objects = args.database.with_name(args.database.name + '.objects')

    with open_core(args.binary) as core, open_journal(args.database, writable) as connection:
        if writable:
            objects.mkdir(exist_ok=True, mode=0o700)
        if objects.is_symlink() or not objects.is_dir():
            raise ValueError('observation object directory must be a real directory')
        seq, head = replay(connection, core, objects)
        if args.command == 'query':
            for query in rows(sys.stdin.buffer):
                print(encode(core({'command': 'query', 'query': query})['view']).decode(), flush=True)
            return
        if args.command == 'export':
            for (payload,) in connection.execute('SELECT payload FROM events ORDER BY seq'):
                sys.stdout.buffer.write(payload + b'\n')
            return

        # Validate the initial journal before admitting a batch. Accumulate acknowledgments
        # and expose the new cursor only after the host's durable transaction commits.
        if args.command == 'append':
            for event in rows(sys.stdin.buffer):
                if event.get('data', {}).get('kind') != 'review':
                    raise ValueError('append admits only independent evaluator review events')
                seq, head = append(connection, core, seq, head, event)
            acknowledgments = [{'events': seq, 'head_sha256': head}]
        else:
            acknowledgments = []
            latest = connection.execute(
                'SELECT seq,source,end_ms FROM windows ORDER BY seq DESC LIMIT 1'
            ).fetchone()
            for window in rows(sys.stdin.buffer):
                body = encode(window)
                sha = digest(body)
                events = make_events(window, sha)
                source, start, end = (window[key] for key in ('source', 'start_ms', 'end_ms'))
                previous = connection.execute('SELECT digest FROM windows WHERE source=? AND start_ms=?',
                                              (source, start)).fetchone()
                if previous is not None:
                    if previous[0] != sha:
                        raise ValueError('retry conflicts with an archived source window')
                    acknowledgments.append(timeline(window, sha, events, 'duplicate'))
                    continue
                if ((latest is None and start != 0)
                        or (latest is not None and (source, start) != latest[1:])):
                    raise ValueError('new window breaks chronological source coverage')
                store_blob(objects, body)
                for event in events:
                    seq, head = append(connection, core, seq, head, event)
                index = 1 if latest is None else latest[0] + 1
                connection.execute('INSERT INTO windows VALUES (?,?,?,?,?,?)',
                                   (index, source, start, end, sha, seq))
                latest = (index, source, end)
                acknowledgments.append(timeline(window, sha, events, 'appended'))
    for reply in acknowledgments:
        print(encode(reply).decode(), flush=True)


if __name__ == '__main__':
    try:
        main()
    except (KeyError, OSError, TypeError, ValueError, sqlite3.Error) as error:
        sys.exit(str(error))
