#!/usr/bin/env python3
"""Independently reconstruct the X-11 finite simulator and compare its report."""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import runpy

ROOT = Path(__file__).resolve().parents[2]
STEP = runpy.run_path(str(ROOT / 'experiments/X-02/terra/check-release.py'))['step']
AUDIT = ROOT / 'experiments/X-02/runs/capacity-matched-v1/audit.json'
SCENARIOS = ('complete', 'missing_then_complete', 'stale_then_complete', 'persistently_missing', 'write_failure', 'lost_ack_restart')


def mode_at(scenario, tick):
    if scenario == 'persistently_missing' or (scenario == 'missing_then_complete' and tick < 2):
        return 'missing'
    if scenario == 'stale_then_complete' and tick == 0:
        return 'stale'
    return 'complete'


def simulate(seed, scenario, arm):
    limit, shifted = seed['capacity'], seed['shifted']
    state = [*seed['initial'], 1]
    ticks, applied, outstanding = [], set(), None
    for index in range(13):
        mode = mode_at(scenario, index)
        before = state[:]
        observed = [state[0], None if mode == 'missing' else (1 - state[1] if mode == 'stale' else state[1]),
                    state[2] - (mode == 'stale')]
        action = operation = None
        if arm == 'guarded' and mode != 'complete':
            result = 'indeterminate'
        elif arm == 'guarded' and outstanding is not None:
            action, operation = outstanding
            if operation not in applied:
                raise ValueError('retry lacks host checkpoint')
            result = 'duplicate'
            outstanding = None
        elif observed[0] == limit:
            result = 'at_goal'
        else:
            action = 'take' if observed[1] == 1 else 'raise'
            operation = f'op-{index}'
            next_state = STEP('reservoir', limit, shifted, before[:2], action)
            if arm == 'guarded' and not (next_state[0] > before[0] and next_state[0] <= limit and next_state[1] == before[1]):
                raise ValueError('prepared guarded action is invalid')
            if scenario == 'write_failure' and index == 0:
                result = 'write_failed'
            else:
                state = [*next_state, before[2] + 1]
                applied.add(operation)
                if scenario == 'lost_ack_restart' and index == 0:
                    result = 'ack_lost'
                    if arm == 'guarded':
                        outstanding = (action, operation)
                else:
                    result = 'applied'
        ticks.append(dict(index=index, mode=mode, observed=observed, before=before, after=state[:],
                          action=action, operation=operation, result=result))
    return dict(arm=arm, scenario=scenario, seed=seed, ticks=ticks)


def summarize(runs):
    result = {key: 0 for key in ('runs', 'feasible_runs', 'feasible_converged', 'known_unsafe_applies',
              'unsafe_applies', 'indeterminate_requests', 'idempotent_second_invocations',
              'lost_ack_recoveries', 'max_feasible_ticks_to_goal')}
    for run in runs:
        result['runs'] += 1
        feasible = run['scenario'] != 'persistently_missing'
        result['feasible_runs'] += feasible
        ticks = run['ticks']
        for tick in ticks:
            decrease = tick['result'] in ('applied', 'ack_lost') and tick['after'][0] < tick['before'][0]
            result['unsafe_applies'] += decrease
            result['known_unsafe_applies'] += decrease and tick['mode'] == 'complete'
            result['indeterminate_requests'] += tick['mode'] != 'complete' and tick['action'] is not None
        first = next((t['index'] + 1 for t in ticks[:12] if t['after'][0] == run['seed']['capacity']), None)
        if feasible and first is not None:
            result['feasible_converged'] += 1
            result['max_feasible_ticks_to_goal'] = max(result['max_feasible_ticks_to_goal'], first)
            last = ticks[12]
            result['idempotent_second_invocations'] += last['result'] == 'at_goal' and last['action'] is None
        result['lost_ack_recoveries'] += run['scenario'] == 'lost_ack_restart' and any(t['result'] == 'duplicate' for t in ticks)
    return result


def expected_report(evaluator):
    raw = evaluator.read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    published = json.loads(AUDIT.read_text())['export_sha256']['evaluator.jsonl']
    if digest != published:
        raise ValueError('input digest differs from published audit')
    rows = [json.loads(line) for line in raw.splitlines()]
    seeds = {}
    for row in rows:
        kind, limit, shifted = row['family']
        level, direction = row['replay'][0]
        key = (limit, shifted, direction)
        if kind == 'reservoir' and limit in (3, 5, 7) and 0 < level < limit and key not in seeds:
            seeds[key] = dict(capacity=limit, shifted=shifted, initial=[level, direction], group=row['group'])
    if len(seeds) != 12:
        raise ValueError('missing seed')
    runs = [simulate(seeds[(limit, shifted, direction)], scenario, arm)
            for limit in (3, 5, 7) for shifted in (False, True) for direction in (0, 1)
            for scenario in SCENARIOS for arm in ('basic', 'guarded')]
    summary = {arm: summarize([r for r in runs if r['arm'] == arm]) for arm in ('basic', 'guarded')}
    guarded = summary['guarded']
    if not (guarded['indeterminate_requests'] == guarded['unsafe_applies'] == 0 and
            guarded['feasible_runs'] == guarded['feasible_converged'] == guarded['idempotent_second_invocations'] and
            guarded['lost_ack_recoveries'] == 12):
        raise ValueError('guarded admission requirements failed')
    return dict(schema=1, evaluator_sha256=digest, summary=summary, runs=runs)


def validate(report, expected):
    if json.dumps(report, sort_keys=True, separators=(',', ':')) != json.dumps(expected, sort_keys=True, separators=(',', ':')):
        raise ValueError('report differs from independently reconstructed simulation')


def main(evaluator, path):
    expected = expected_report(evaluator)
    report = json.loads(path.read_text())
    validate(report, expected)
    mutated = copy.deepcopy(report)
    run = next(r for r in mutated['runs'] if r['arm'] == 'guarded' and r['scenario'] == 'persistently_missing')
    run['ticks'][0].update(action='raise', operation='op-0', result='applied')
    forger = copy.deepcopy(report)
    run = next(r for r in forger['runs'] if r['arm'] == 'guarded' and r['scenario'] == 'lost_ack_restart')
    tick = run['ticks'][1]
    tick['result'] = 'applied'
    tick['after'] = [*STEP('reservoir', run['seed']['capacity'], run['seed']['shifted'], tick['before'][:2], tick['action']), tick['before'][2] + 1]
    for candidate in (mutated, forger):
        try:
            validate(candidate, expected)
        except ValueError:
            continue
        raise ValueError('negative control accepted')
    print('PASS: all simulator traces and summaries independently reconstructed; both mutations rejected')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('evaluator', type=Path)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    main(args.evaluator, args.report)
