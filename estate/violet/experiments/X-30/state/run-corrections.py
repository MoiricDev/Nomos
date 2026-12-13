#!/usr/bin/env python3
"""Run paired, answer-free correction requests through both frozen memory policies."""
import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import subprocess
import sys

from journal import check_keys, encode, rows, strict_json

BUDGET = 4096
UNKNOWN = 'violet:x30:explicitly-unknown'


@contextmanager
def candidate(binary, *args):
    with subprocess.Popen([str(binary.resolve(strict=True)), *args],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as process:
        def call(request):
            process.stdin.write(encode(request) + b'\n')
            process.stdin.flush()
            raw = process.stdout.readline(256 * 1024 + 1)
            if not raw or len(raw) > 256 * 1024:
                raise ValueError('candidate produced a missing or oversized reply')
            return strict_json(raw)

        try:
            yield call
        finally:
            process.stdin.close()
            process.stdout.close()
        if process.wait() != 0:
            raise ValueError('candidate exited unsuccessfully')


def reference_views(events):
    # This is a wire projection for the X-29 comparator. Preserve all supplied
    # scope, time, source, accepted/rejected and supersession information it consumes.
    seen = {}
    for event in events:
        data = event['data']
        if data['kind'] != 'review':
            seen[event['id']] = event
            yield event['id'], None
            continue
        if not data['accepted']:
            yield event['id'], None
            continue
        proposal = seen.get(data['proposal'])
        checked = [seen.get(key) for key in data['evidence']]
        if (proposal is None or proposal['data']['kind'] != 'propose'
                or not checked or any(row is None or row['data']['kind'] != 'observe'
                                      for row in checked)):
            yield event['id'], False
            continue
        claim = proposal['data']['claim']
        if claim['value'] == UNKNOWN:
            raise ValueError('fixture uses the reserved comparator null representation')
        # Encode multiple supporting sources into a stable opaque source identity.
        # The incumbent continues to guard equality and chronology itself.
        sources = sorted({row['data']['span']['source'] for row in checked})
        yield event['id'], {
            'id': event['id'], 'observed': event['observed_ms'],
            'effective': claim['effective_ms'], 'source': encode(sources).decode(),
            'entity': claim['entity'], 'relation': f"{claim['scope']}:{claim['predicate']}",
            'object': UNKNOWN if claim['value'] is None else claim['value'],
            'supersedes': data['supersedes'],
        }


def typed_apply(call, events):
    rejected = []
    for event in events:
        result = call({'command': 'event', 'event': event})
        if 'error' in result:
            rejected.append(event['id'])
        elif result.get('admission') not in ('appended', 'duplicate'):
            raise ValueError('invalid typed candidate admission')
    return rejected


def guarded_apply(call, projections):
    rejected = []
    for ident, event in projections:
        if event is False:
            rejected.append(ident)
        elif event is not None:
            result = call({'op': 'observe', 'event': event})
            if result['status'] == 'rejected':
                rejected.append(ident)
            elif result['status'] not in ('applied', 'duplicate'):
                raise ValueError('invalid guarded candidate admission')
    return rejected


def typed_query(call, query):
    response = call({'command': 'query', 'query': query})
    if 'error' in response:
        raise ValueError(f"typed query rejected: {response['error']}")
    return response['view']


def guarded_query(call, query, event_by_id):
    response = call({'op': 'query', 'query': {
        'entity': query['entity'], 'relation': f"{query['scope']}:{query['predicate']}",
        'at': query['at_ms'],
    }})
    if response['status'] != 'ok':
        raise ValueError('guarded query rejected')
    supports = []
    for ident in response['evidence_ids']:
        row = event_by_id[ident]['data']
        supports.append({'review': ident, 'proposal': row['proposal'],
                         'observations': row['evidence']})
    value = response['value']
    known = value not in (None, UNKNOWN)
    result = {'status': 'known' if known else 'unknown', 'value': value if known else None,
              'support': supports}
    return result if len(encode(result)) <= query['max_bytes'] else {
        'status': 'out_of_budget', 'value': None, 'support': [],
    }


def run_world(bin_path, before, delta, before_query, after_query, *options):
    complete = before + delta
    with candidate(bin_path, *options) as call:
        if typed_apply(call, before):
            raise ValueError('initial typed evidence failed admission')
        pre = typed_query(call, before_query)
        removed = typed_query(call, after_query)
        rejected = typed_apply(call, delta)
        after = typed_query(call, after_query)
        state = encode(call({'command': 'snapshot'})['snapshot'])
    with candidate(bin_path, *options) as fresh:
        replay_rejected = typed_apply(fresh, complete)
        restored = (encode(fresh({'command': 'snapshot'})['snapshot']) == state
                    and typed_query(fresh, after_query) == after
                    and replay_rejected == rejected)
    return {'before': pre, 'after': after, 'removed': removed, 'rejected_delta': rejected,
            'restored': restored}


def run_guarded(bin_path, before, delta, before_query, after_query):
    complete = before + delta
    projections = list(reference_views(complete))
    by_id = {event['id']: event for event in complete}
    with candidate(bin_path, 'guarded-timestamp') as call:
        if guarded_apply(call, projections[:len(before)]):
            raise ValueError('initial guarded evidence failed admission')
        pre = guarded_query(call, before_query, by_id)
        removed = guarded_query(call, after_query, by_id)
        rejected = guarded_apply(call, projections[len(before):])
        after = guarded_query(call, after_query, by_id)
        state = call({'op': 'snapshot'})['state']
    with candidate(bin_path, 'guarded-timestamp') as fresh:
        restore = fresh({'op': 'restore', 'state': state})
        restored = (restore == {'status': 'restored'}
                    and encode(fresh({'op': 'snapshot'})['state']) == encode(state)
                    and guarded_query(fresh, after_query, by_id) == after)
    return {'before': pre, 'after': after, 'removed': removed, 'rejected_delta': rejected,
            'restored': restored}


def run_case(row, world_bin, h3_bin):
    check_keys(row, {'id', 'base', 'delta', 'before_query', 'after_query'})
    base, delta = row['base'], row['delta']
    complete = base + delta
    pair = {key: len(encode(value)) for key, value in [('before', base), ('after', complete)]}
    before_query, after_query = row['before_query'], row['after_query']
    if max(pair.values()) > BUDGET or any(
        query['max_bytes'] != BUDGET for query in (before_query, after_query)
    ):
        raise ValueError('case violates the fixed 4 KiB read and response budget')
    return {'id': row['id'], 'read_bytes': pair, 'arms': {
        'typed': run_world(world_bin, base, delta, before_query, after_query),
        'guarded_timestamp': run_world(world_bin, base, delta, before_query, after_query, '--scan-journal'),
        'legacy_x29_timestamp': run_guarded(h3_bin, base, delta, before_query, after_query),
    }}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ['world_bin', 'h3_bin', 'input', 'output']:
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    with args.input.open('rb') as source:
        pairs = list(rows(source))
    ids = [row['id'] for row in pairs]
    if len(ids) != 32 or len(set(ids)) != 32:
        raise ValueError('expected exactly 32 distinct sealed correction pairs')
    with args.output.open('xb') as f:
        for pair in pairs:
            f.write(encode(run_case(pair, args.world_bin, args.h3_bin)) + b'\n')
            f.flush()
        os.fsync(f.fileno())


if __name__ == '__main__':
    try:
        main()
    except (KeyError, OSError, TypeError, ValueError) as error:
        sys.exit(str(error))
