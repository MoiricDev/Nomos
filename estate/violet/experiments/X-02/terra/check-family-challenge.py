#!/usr/bin/env python3
"""Independently replay family traces and qualify synthetic scoped evidence."""
import argparse
import json
from collections import defaultdict
from pathlib import Path


def records(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def move(kind, limit, shifted, state, action):
    visible, hidden = state
    if kind == 'reservoir':
        if action == 'reverse':
            return visible, 1 - hidden
        amount = (2 if shifted and action == 'take' else 1) * (1 if action == 'raise' else -1)
        return max(0, min(limit, visible + amount * (-1 if hidden else 1))), hidden
    if kind == 'escrow':
        if action == 'deposit':
            return visible, min(2, hidden + 1)
        if action == 'cancel':
            return visible, 0
        if shifted and visible + hidden > limit:
            return visible, hidden
        return min(limit, visible + hidden), 0
    if action == 'brake':
        return visible, 0
    if action == 'coast':
        return (visible + hidden) % (limit + 1), hidden
    new_hidden = (hidden + 1) % 3
    return (visible + (hidden if shifted else new_hidden)) % (limit + 1), new_hidden


def check_families(output):
    first, repeat = output / 'first', output / 'repeat'
    rows = records(first / 'evaluator.jsonl')
    assert len(rows) == 4672
    by_split = defaultdict(set)
    families = {}
    for row in rows:
        kind, limit, shifted = row['family']
        payload, replay = row['payload'], row['replay']
        assert payload['mechanism'] == kind and payload['limit'] == limit
        assert len(replay) == len(row['canonical_actions']) + 1
        for i, action in enumerate(row['canonical_actions']):
            assert move(kind, limit, shifted, replay[i], action) == tuple(replay[i + 1])
        assert payload['observations'] == [state[0] for state in replay]
        family = (kind, limit, shifted)
        assert families.setdefault(family, row['split']) == row['split']
        by_split[row['split']].add(json.dumps(payload, sort_keys=True))
    assert len(families) == 18
    for name, expected in by_split.items():
        path = first / f'{name}.jsonl'
        got = [json.dumps(record, sort_keys=True) for record in records(path)]
        assert len(got) == len(set(got)) and set(got) == expected
    for path in first.iterdir():
        assert path.read_bytes() == (repeat / path.name).read_bytes()
    print('X-02: 4672 full independently replayed traces, 18 disjoint semantic families, exports and repeats pass')


def check_challenge(project, output):
    fixture = project / 'experiments/X-14/qualification/fixtures'
    corpus = records(fixture / 'corpus.jsonl')
    questions = {q['id']: q for q in records(fixture / 'questions.jsonl')}
    predictions = records(output / 'predictions.jsonl')
    index = {r['id']: r for r in corpus}
    correct = defaultdict(int)
    for prediction in predictions:
        q = questions[prediction['id']]
        inventories = [r for r in corpus if r['type'] == 'inventory' and r['scope'] == q['scope']]
        assert len(inventories) == 1
        inventory = inventories[0]
        assert inventory['coverage'] == 'complete'
        ids = inventory['receipts']
        assert len(ids) <= 1
        if not ids:
            verdict, evidence = 'unknown', [inventory['id']]
        else:
            receipt = index[ids[0]]
            assert receipt['scope'] == q['scope'] and receipt['finalized'] and receipt['type'] == 'receipt'
            verdict, evidence = receipt['verdict'], [inventory['id'], receipt['id']]
        assert prediction['conclusion'] == verdict and set(prediction['evidence']) == set(evidence)
        assert set(evidence) <= set(prediction['retrieval']) and len(prediction['retrieval']) <= 8
        correct[(q['partition'], prediction['arm'])] += 1
    assert len(predictions) == 2 * len(questions)
    assert correct == {('development', 'typed'): 8, ('development', 'bm25'): 8,
                       ('evaluation', 'typed'): 24, ('evaluation', 'bm25'): 24}
    print('X-14: derived all 32 scopes from public inventories and receipts; both arms match conclusions and exact evidence')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('output', type=Path, help='directory containing x02/ and x14/')
    args = parser.parse_args()
    project = Path(__file__).resolve().parents[3]
    check_families(args.output / 'x02')
    check_challenge(project, args.output / 'x14')
