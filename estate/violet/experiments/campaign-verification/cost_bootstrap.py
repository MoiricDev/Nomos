#!/usr/bin/env python3
"""Replay X-16 capped-cost contrasts from independently verified scored cases.

Inputs use the accuracy replay's root/arm/seed shape, but each case is an object
with pass1, success, capped_calls and capped_seconds. Actual timed replay and
censoring must be validated independently before making this input.
"""
import hashlib
import json
import random
import struct
import sys

SEEDS = ('11', '29', '47', '67', '89')
METRICS = ('pass1', 'success', 'capped_calls', 'capped_seconds')

def replay(data):
    if data['lane'] != 'X-16':
        raise ValueError('wrong lane')
    roots = data['roots']
    ids = [r['id'] for r in roots]
    if len(ids) != len(set(ids)) or not all(isinstance(i, str) for i in ids):
        raise ValueError('invalid root IDs')
    groups = [[r for r in sorted(roots, key=lambda r: r['id']) if r['stratum'] == s] for s in ('matched', 'shift')]
    if sum(map(len, groups)) != len(roots) or any(not g or len(g) > 65535 for g in groups):
        raise ValueError('invalid strata')
    pairs = data['contrasts']
    if not pairs or any(len(p) != 2 or p[0] == p[1] for p in pairs):
        raise ValueError('invalid contrasts')
    arms = sorted({arm for pair in pairs for arm in pair})
    for root in roots:
        counts = set()
        for arm in arms:
            seeds = root['arms'][arm]
            if set(seeds) != set(SEEDS):
                raise ValueError('incomplete seeds')
            for seed in SEEDS:
                cases = seeds[seed]
                if not cases:
                    raise ValueError('empty case set')
                counts.add(len(cases))
                for c in cases:
                    if any(type(c.get(m)) is not int or c[m] not in (0, 1) for m in METRICS[:2]):
                        raise ValueError('invalid quality outcome')
                    if type(c.get('capped_calls')) is not int or not 0 <= c['capped_calls'] <= 8:
                        raise ValueError('invalid capped calls')
                    if type(c.get('capped_seconds')) not in (int, float) or not 0 <= c['capped_seconds'] <= 5:
                        raise ValueError('invalid capped time')
                    if not c['success'] and (c['capped_calls'] != 8 or c['capped_seconds'] != 5):
                        raise ValueError('unsolved case must receive both caps')
        if len(counts) != 1:
            raise ValueError('unpaired case counts')
    def root_mean(root, arm, metric):
        return sum(sum(c[metric] for c in root['arms'][arm][seed]) / len(root['arms'][arm][seed]) for seed in SEEDS) / 5
    values = [{arm: {metric: [[root_mean(r, arm, metric) for r in g] for g in groups]
                     for metric in METRICS} for arm in arms}][0]
    def mean(arm, metric, sample):
        return sum(0.5 * sum(values[arm][metric][k][i] for i in indices) / len(indices) for k, indices in enumerate(sample))
    def compare(pair, sample):
        a,b = pair
        diffs = {m: mean(a,m,sample) - mean(b,m,sample) for m in METRICS[:2]}
        for m in METRICS[2:]:
            denominator = mean(b,m,sample)
            if denominator <= 0:
                raise ValueError('undefined relative saving')
            diffs[m] = 1 - mean(a,m,sample) / denominator
        return diffs
    rng = random.Random(413)
    digest = hashlib.sha256()
    draws = [{m: [] for m in METRICS} for _ in pairs]
    for _ in range(20_000):
        sample = []
        for g in groups:
            idx = [rng.randrange(len(g)) for _ in g]
            for i in idx:
                digest.update(struct.pack('<H',i))
            sample.append(idx)
        for j,pair in enumerate(pairs):
            for m,v in compare(pair,sample).items():
                draws[j][m].append(v)
    full = [list(range(len(g))) for g in groups]
    contrasts = []
    for j,pair in enumerate(pairs):
        point = compare(pair,full)
        contrasts.append({'challenger':pair[0], 'control':pair[1],
                          'metrics':{m:{'point':point[m], 'lower_2_5':sorted(draws[j][m])[499],
                                        'upper_97_5':sorted(draws[j][m])[19499]} for m in METRICS}})
    return {'lane':'X-16', 'python':sys.version, 'bootstrap_seed':413, 'replicates':20000,
            'matrix_sha256':digest.hexdigest(), 'quantile_indices_zero_based':[499,19499],
            'root_counts':{'matched':len(groups[0]),'shift':len(groups[1])}, 'contrasts':contrasts}

if __name__ == '__main__':
    with open(sys.argv[1], encoding='utf-8') as f:
        print(json.dumps(replay(json.load(f)),sort_keys=True,allow_nan=False))
