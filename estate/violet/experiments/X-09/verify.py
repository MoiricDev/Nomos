#!/usr/bin/env python3
"""Independently replay and check the frozen X-09 scoped-verdict report."""
import argparse
import copy
import hashlib
from itertools import product
import json
from pathlib import Path
import runpy

ROOT = Path(__file__).resolve().parents[2]
AUDIT = ROOT / 'experiments/X-02/runs/capacity-matched-v1/audit.json'
STEP = runpy.run_path(str(ROOT / 'experiments/X-02/terra/check-release.py'))['step']
CAPACITIES = [3, 5, 7]
ACTIONS = ['raise', 'take', 'reverse']


def expected_report(evaluator):
    raw = evaluator.read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    published = json.loads(AUDIT.read_text())['export_sha256']['evaluator.jsonl']
    if digest != published:
        raise ValueError('evaluator SHA-256 does not match published X-02 audit')
    rows = [json.loads(line) for line in raw.splitlines()]
    scope = dict(mechanism='reservoir', capacities=CAPACITIES, shifted=[False, True], actions=ACTIONS, horizon=1)
    count = 0
    for limit in CAPACITIES:
        for shifted, visible, hidden, action in product((False, True), range(limit + 1), (0, 1), ACTIONS):
            result = STEP('reservoir', limit, shifted, (visible, hidden), action)
            if not (0 <= result[0] <= limit and result[1] in (0, 1)):
                raise ValueError('reservoir closure violated')
            count += 1
    if count != 216:
        raise ValueError('unexpected proof domain size')
    witness = None
    for row in rows:
        kind, limit, shifted = row['family']
        if kind != 'reservoir' or not shifted:
            continue
        for i, action in enumerate(row['canonical_actions']):
            before, after = row['replay'][i:i + 2]
            if abs(after[0] - before[0]) > 1:
                if list(STEP(kind, limit, shifted, before, action)) != after:
                    raise ValueError('witness transition does not replay')
                witness = dict(group=row['group'], capacity=limit, shifted=shifted,
                               step=i, action=action, before=before, after=after)
                break
        if witness:
            break
    if witness is None:
        raise ValueError('missing reservoir motion counterexample')
    group_order, groups = [], {}
    for row in rows:
        if row['split'] != 'long_horizon' or row['family'][0] != 'rotor':
            continue
        group = row['group']
        if group not in groups:
            groups[group] = {}
            group_order.append(group)
        hidden = row['replay'][0][1]
        trace = (tuple(row['family']), tuple(row['canonical_actions']),
                 tuple(map(tuple, row['replay'])), tuple(row['payload']['observations']))
        if hidden in groups[group] and groups[group][hidden] != trace:
            raise ValueError('alias rows disagree on replay')
        groups[group][hidden] = trace
    if len(group_order) < 6:
        raise ValueError('fewer than six rotor groups')
    checked_traces = checked_steps = 0
    for group in group_order[:6]:
        for family, actions, replay, observations in groups[group].values():
            kind, limit, shifted = family
            if len(replay) != len(actions) + 1 or tuple(state[0] for state in replay) != observations:
                raise ValueError('invalid rotor trace projection')
            for i, action in enumerate(actions):
                if STEP(kind, limit, shifted, replay[i], action) != replay[i + 1]:
                    raise ValueError('rotor replay mismatch')
                checked_steps += 1
            checked_traces += 1
    observed = sum(row['family'][0] == 'rotor' and row['family'][1] == 9 for row in rows)
    if observed:
        raise ValueError('unreleased capacity is no longer absent')
    return dict(schema=1, evaluator_sha256=digest, claims=[
        dict(id='reservoir_state_closure', scope=scope, verdict='Proved', evidence=dict(checked_transitions=count)),
        dict(id='reservoir_unit_motion', scope=copy.deepcopy(scope), verdict='Refuted', evidence=witness),
        dict(id='long_rotor_replay', scope=dict(mechanism='rotor', partition='long_horizon', sample_groups=6),
             verdict='Tested', evidence=dict(groups=group_order[:6], available_groups=len(group_order),
                                             checked_traces=checked_traces, checked_steps=checked_steps)),
        dict(id='unreleased_rotor_capacity', scope=dict(mechanism='rotor', capacity=9),
             verdict='Unknown', evidence=dict(observed_rows=observed)),
    ])


def validate(report, expected):
    if json.dumps(report, sort_keys=True, separators=(',', ':')) != json.dumps(expected, sort_keys=True, separators=(',', ':')):
        raise ValueError('report differs from independently recomputed scoped results')


def main(evaluator, report_path):
    expected = expected_report(evaluator)
    report = json.loads(report_path.read_text())
    validate(report, expected)
    for index in (2, 3):
        forged = copy.deepcopy(report)
        forged['claims'][index]['verdict'] = 'Proved'
        try:
            validate(forged, expected)
        except ValueError:
            pass
        else:
            raise ValueError('false promotion was accepted')
    forged = copy.deepcopy(report)
    forged['claims'][0]['scope']['shifted'][0] = 0
    try:
        validate(forged, expected)
    except ValueError:
        pass
    else:
        raise ValueError('boolean-to-integer substitution was accepted')
    forged = copy.deepcopy(report)
    forged['claims'][1]['evidence']['after'][0] += 1
    try:
        validate(forged, expected)
    except ValueError:
        pass
    else:
        raise ValueError('forged witness was accepted')
    print('PASS: published input digest, 216 closure transitions, replayed counterexample, sampled rotor traces, absent capacity, and four negative controls')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('evaluator', type=Path)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    main(args.evaluator, args.report)
