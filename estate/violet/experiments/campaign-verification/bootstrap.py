#!/usr/bin/env python3
"""Replay registered paired root bootstrap from independently graded per-case outcomes.

Input: JSON {lane, roots:[{id,stratum,arms:{arm:{seed:[0|1,...]}}}],
contrasts:[[challenger,control],...]}. All arms must have all five seeds and
same case count within each root. Failed assigned cases must be represented by 0.
Inputs must be produced from frozen predictions and independent truth; this
replayer does not establish projection integrity or grading correctness.
"""
import hashlib
import json
import random
import struct
import sys

SEEDS = ('11', '29', '47', '67', '89')
STRATA = {'X-15': ('matched', 'depth', 'topology'), 'X-16': ('matched', 'shift')}
WEIGHTS = {'X-15': (0.5, 0.25, 0.25), 'X-16': (0.5, 0.5)}


def replay(data):
    lane = data['lane']
    strata = STRATA[lane]
    weights = WEIGHTS[lane]
    roots = data['roots']
    ids = [r['id'] for r in roots]
    if len(ids) != len(set(ids)) or not all(isinstance(i, str) for i in ids):
        raise ValueError('root IDs must be unique strings')
    groups = [[r for r in sorted(roots, key=lambda r: r['id']) if r['stratum'] == s] for s in strata]
    if sum(map(len, groups)) != len(roots) or any(not g or len(g) > 65535 for g in groups):
        raise ValueError('invalid strata or root count')
    contrasts = data['contrasts']
    arms = sorted({a for pair in contrasts for a in pair})
    if not arms or any(len(pair) != 2 or pair[0] == pair[1] for pair in contrasts):
        raise ValueError('invalid contrasts')
    for root in roots:
        lengths = set()
        for arm in arms:
            values = root['arms'][arm]
            if set(values) != set(SEEDS):
                raise ValueError('incomplete seed block')
            for seed in SEEDS:
                row = values[seed]
                if not row or any(type(v) is not int or v not in (0, 1) for v in row):
                    raise ValueError('invalid case outcome')
                lengths.add(len(row))
        if len(lengths) != 1:
            raise ValueError('unpaired root cases')
    def root_score(root, arm, seed):
        row = root['arms'][arm][seed]
        return sum(row) / len(row)
    # Root, contrast, seed. Precompute to avoid mutating or reordering observations.
    diffs = [[[[root_score(r, a, s) - root_score(r, b, s) for s in SEEDS]
               for a, b in contrasts] for r in group] for group in groups]
    def aggregate(sample, ci, seed=None):
        return sum(w * sum((sum(diffs[k][i][ci]) / 5 if seed is None else diffs[k][i][ci][seed])
                           for i in indices) / len(indices)
                   for k, (w, indices) in enumerate(zip(weights, sample)))
    full = [list(range(len(g))) for g in groups]
    rng = random.Random(413)
    digest = hashlib.sha256()
    draws = [[] for _ in contrasts]
    by_stratum = [[[] for _ in strata] for _ in contrasts]
    for _ in range(20_000):
        sample = []
        for g in groups:
            indices = [rng.randrange(len(g)) for _ in g]
            for i in indices:
                digest.update(struct.pack('<H', i))
            sample.append(indices)
        for ci in range(len(contrasts)):
            draws[ci].append(aggregate(sample, ci))
            for k, indices in enumerate(sample):
                by_stratum[ci][k].append(sum(sum(diffs[k][i][ci]) / 5 for i in indices) / len(indices))
    result = []
    for ci, pair in enumerate(contrasts):
        ordered = sorted(draws[ci])
        result.append({'challenger': pair[0], 'control': pair[1], 'point': aggregate(full, ci),
                       'lower_2_5': ordered[499], 'upper_97_5': ordered[19499],
                       'per_seed': {s: aggregate(full, ci, j) for j, s in enumerate(SEEDS)},
                       'strata': {name: {'point': sum(sum(v[ci]) / 5 for v in diffs[k]) / len(diffs[k]),
                                          'lower_2_5': sorted(by_stratum[ci][k])[499],
                                          'upper_97_5': sorted(by_stratum[ci][k])[19499]}
                                   for k, name in enumerate(strata)}})
    return {'lane': lane, 'python': sys.version, 'bootstrap_seed': 413, 'replicates': 20_000,
            'matrix_sha256': digest.hexdigest(), 'quantile_indices_zero_based': [499, 19499],
            'root_counts': dict(zip(strata, map(len, groups))), 'contrasts': result}


if __name__ == '__main__':
    with open(sys.argv[1], encoding='utf-8') as src:
        print(json.dumps(replay(json.load(src)), sort_keys=True, allow_nan=False))
