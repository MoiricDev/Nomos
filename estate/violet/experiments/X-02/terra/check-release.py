#!/usr/bin/env python3
"""Independently validate a finite-world release and its private evaluator traces."""
import argparse
from collections import Counter, defaultdict
import hashlib
from itertools import product
import json
from pathlib import Path

WORLD = json.loads((Path(__file__).resolve().parents[1] / 'families/fixtures/worlds.json').read_text())
KINDS = WORLD['mechanisms']
SPLITS = ('train', 'validation', 'iid', 'compositional', 'novel_object', 'long_horizon', 'shifted_environment')
CAPACITIES = (3, 5, 7)
STANDARD = ('aa', 'ab', 'ba', 'bb', 'cc')
COMPOSITION = ('ac', 'bc', 'ca', 'cb')
LONG = tuple(WORLD['splits']['long_horizon']['templates'])
PUBLIC = {'mechanism', 'limit', 'object', 'actions', 'observations'}


def step(kind, limit, shifted, state, action):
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
    if kind == 'rotor':
        if action == 'brake':
            return visible, 0
        if action == 'coast':
            return (visible + hidden) % (limit + 1), hidden
        speed = (hidden + 1) % 3
        return (visible + (hidden if shifted else speed)) % (limit + 1), speed
    raise ValueError(kind)


def read_jsonl(path):
    rows = []
    for line_number, line in enumerate(path.read_text().splitlines(), 1):
        try:
            rows.append(json.loads(line))
        except ValueError as exc:
            raise ValueError(f'{path}:{line_number}: invalid JSON') from exc
    return rows


def render(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'))


def main(directory, repeat):
    # Examine every possible state/action registry, including the baseline used
    # for each shifted trace, and require that each shifted mechanism can differ.
    for kind, limit in product(KINDS, CAPACITIES):
        world = KINDS[kind]
        differences = 0
        for visible, hidden, action in product(range(limit + 1), world['hidden'], world['actions']):
            for shifted in (False, True):
                result = step(kind, limit, shifted, (visible, hidden), action)
                assert 0 <= result[0] <= limit and result[1] in world['hidden']
            differences += step(kind, limit, False, (visible, hidden), action) != step(kind, limit, True, (visible, hidden), action)
        assert differences, (kind, limit, 'shift has no effect')

    rows = read_jsonl(directory / 'evaluator.jsonl')
    assert rows, 'empty evaluator'
    assert len(rows) == len({render(row) for row in rows}), 'duplicate evaluator row'
    projections = defaultdict(set)
    assignments, hashes, strata = {}, {}, defaultdict(set)
    surfaces = defaultdict(set)
    hidden_starts = defaultdict(set)
    coverage = defaultdict(set)
    for n, row in enumerate(rows, 1):
        assert set(row) == {'split', 'canonical_actions', 'family', 'replay', 'group', 'payload'}, n
        split, payload = row['split'], row['payload']
        assert split in SPLITS and set(payload) == PUBLIC, n
        family = row['family']
        assert isinstance(family, list) and len(family) == 3, n
        kind, limit, shifted = family
        assert kind in KINDS and type(limit) is int and limit in CAPACITIES, n
        assert type(shifted) is bool and shifted == (split == 'shifted_environment'), n
        assert payload['mechanism'] == kind and payload['limit'] == limit, n
        world = KINDS[kind]
        allowed_objects = ((f'{kind}-unseen', f'{kind}-unseen-relabeled') if split == 'novel_object'
                           else (f'{kind}-primary', f'{kind}-relabeled'))
        assert payload['object'] in allowed_objects, n
        actions = row['canonical_actions']
        assert isinstance(actions, list) and all(a in world['actions'] for a in actions), n
        template = ''.join('abc'[world['actions'].index(a)] for a in actions)
        allowed = COMPOSITION if split == 'compositional' else LONG if split == 'long_horizon' else STANDARD
        assert template in allowed, (n, split, template)
        aliases = world['aliases']
        assert payload['actions'] in (actions, [aliases[a] for a in actions]), n
        replay = row['replay']
        assert isinstance(replay, list) and len(replay) == len(actions) + 1, n
        for state in replay:
            assert isinstance(state, list) and len(state) == 2, n
            assert type(state[0]) is int and 0 <= state[0] <= limit, n
            assert type(state[1]) is int and state[1] in world['hidden'], n
        for i, action in enumerate(actions):
            assert list(step(kind, limit, shifted, replay[i], action)) == replay[i + 1], (n, i)
        assert payload['observations'] == [s[0] for s in replay], n
        if shifted:
            baseline = tuple(replay[0])
            baseline_visible = [baseline[0]]
            for action in actions:
                baseline = step(kind, limit, False, baseline, action)
                baseline_visible.append(baseline[0])
            assert baseline_visible != payload['observations'], (n, 'shifted trace does not witness visible shift')
        # Group by canonical model input: outcome and surface aliases do not
        # distinguish inputs that must remain in one partition.
        key = (kind, limit, tuple(actions), payload['observations'][0])
        group = row['group']
        canonical = [kind, limit, actions, payload['observations'][0]]
        expected_hash = hashlib.sha256(json.dumps(canonical, ensure_ascii=True, separators=(',', ':')).encode()).hexdigest()
        assert group == expected_hash, (n, 'incorrect group hash')
        assert hashes.setdefault(group, key) == key, (n, 'group hash collision')
        assert assignments.setdefault(key, (split, group)) == (split, group), (n, 'group crossed split or changed hash')
        hidden_starts[key].add(replay[0][1])
        surfaces[(key, tuple(payload['observations']))].add((payload['object'], tuple(payload['actions'])))
        strata[(split, kind, limit, template)].add(key)
        coverage[(split, kind, limit)].add(template)
        projections[split].add(render(payload))
    for split, kind, limit in product(SPLITS, KINDS, CAPACITIES):
        allowed = COMPOSITION if split == 'compositional' else LONG if split == 'long_horizon' else STANDARD
        found = coverage[(split, kind, limit)]
        if split == 'shifted_environment':
            assert found and found <= set(allowed), (split, kind, limit, found)
            count = sum(len(strata[(split, kind, limit, template)]) for template in allowed)
            assert 1 <= count <= 3, (split, kind, limit, count)
            assert all(len(strata[(split, kind, limit, template)]) <= 1 for template in allowed), (split, kind, limit, 'multiple groups per template')
        elif split == 'novel_object':
            assert found and found <= set(allowed), (split, kind, limit, found)
        else:
            assert found == set(allowed), (split, kind, limit, found)
    for key, actual_hidden in hidden_starts.items():
        kind, limit, actions, initial_visible = key
        split, _ = assignments[key]
        expected_hidden = set()
        for hidden in KINDS[kind]['hidden']:
            initial = (initial_visible, hidden)
            if split != 'shifted_environment':
                expected_hidden.add(hidden)
                continue
            traces = []
            for shifted in (False, True):
                state = initial
                visible = [state[0]]
                for action in actions:
                    state = step(kind, limit, shifted, state, action)
                    visible.append(state[0])
                traces.append(visible)
            if traces[0] != traces[1]:
                expected_hidden.add(hidden)
        assert actual_hidden == expected_hidden, (key, 'incomplete hidden starts', actual_hidden, expected_hidden)
    for (key, _observations), variants in surfaces.items():
        kind, _, actions, _ = key
        split, _ = assignments[key]
        objects = ((f'{kind}-unseen', f'{kind}-unseen-relabeled') if split == 'novel_object'
                   else (f'{kind}-primary', f'{kind}-relabeled'))
        alias_actions = tuple(KINDS[kind]['aliases'][action] for action in actions)
        assert variants == set(product(objects, (actions, alias_actions))), (key, 'incomplete alias closure')
    for kind, limit, template in product(KINDS, CAPACITIES, STANDARD):
        counts = [len(strata[(split, kind, limit, template)]) for split in ('train', 'validation', 'iid')]
        assert counts[0] > 0 and len(set(counts)) == 1, (kind, limit, template, counts)
    for split in SPLITS:
        public = read_jsonl(directory / f'{split}.jsonl')
        encoded = [render(row) for row in public]
        assert len(encoded) == len(set(encoded)), (split, 'duplicate public payload')
        assert set(encoded) == projections[split], (split, 'evaluator projection mismatch')
    if repeat:
        for name in (*[f'{s}.jsonl' for s in SPLITS], 'evaluator.jsonl'):
            assert (directory / name).read_bytes() == (repeat / name).read_bytes(), (name, 'repeat differs')
    print(f'PASS: {len(rows)} evaluator traces, {len(assignments)} disjoint normalized groups, seven public projections')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('release', type=Path)
    parser.add_argument('repeat', nargs='?', type=Path)
    args = parser.parse_args()
    main(args.release, args.repeat)
