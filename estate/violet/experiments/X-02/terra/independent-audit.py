#!/usr/bin/env python3
"""Independently audit pilot artifacts; no imports from candidate implementations."""
import argparse
import csv
import hashlib
import itertools
import json
import sqlite3
from pathlib import Path

CORPUS_HASH = '46504c60d56d4dcb2585d771f4c329fac8752d9a1f3cd516035c976c8101589c'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_jsonl(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def trace(state, actions):
    visible, latch = state
    states = [f'{visible}{latch}']
    for action in actions:
        if action == 'arm':
            latch = 1
        elif action == 'clear':
            latch = 0
        else:
            visible, latch = visible ^ latch, 0
        states.append(f'{visible}{latch}')
    return states


def check_world(root):
    expected = {}
    actions = ('arm', 'clear', 'pulse')
    for length in (1, 2, 3):
        for program in itertools.product(actions, repeat=length):
            traces = [trace(state, program) for state in itertools.product((0, 1), repeat=2)]
            key = ''.join(''.join(s[0] for s in states) + states[-1][1] for states in traces)
            residue = 0
            for bit in key:
                residue = (2 * residue + int(bit)) % 7
            split = 'test' if residue == 0 else 'development' if residue == 1 else 'train'
            for states in traces:
                expected[(','.join(program), ','.join(states))] = split
    with (root / 'corpus/evaluator.tsv').open() as stream:
        rows = list(csv.DictReader(stream, delimiter='\t'))
    actual = {(r['actions'], r['states_visible_latch']): r['split'] for r in rows}
    assert len(rows) == len(actual) == len(expected) == 156 and actual == expected
    candidate_sets = {}
    for split in ('train', 'development', 'test'):
        with (root / f'corpus/{split}.tsv').open() as stream:
            rows = list(csv.DictReader(stream, delimiter='\t'))
        got = {(r['actions'], r['observations']) for r in rows}
        wanted = {(a, ''.join(s[0] for s in states.split(',')))
                  for (a, states), part in expected.items() if part == split}
        assert got == wanted and len(got) == len(rows)
        candidate_sets[split] = got
    for a, b in itertools.combinations(candidate_sets, 2):
        assert not candidate_sets[a] & candidate_sets[b]
    for name in ('train.tsv', 'development.tsv', 'test.tsv', 'evaluator.tsv'):
        assert (root / 'corpus' / name).read_bytes() == (root / 'repeat' / name).read_bytes()
    print('X-02: 156 traces, split keys, exports and repeat passed',
          {key: len(value) for key, value in candidate_sets.items()})


def check_retrieval(output, questions_path, key_path):
    database = output / 'baseline.sqlite3'
    assert digest(database) == CORPUS_HASH
    questions = {q['id']: q for q in read_jsonl(questions_path)}
    keys = {q['id']: q for q in read_jsonl(key_path)}
    score = json.loads((output / 'score.json').read_text())
    assert score['key_sha256'] == digest(key_path)
    with sqlite3.connect(f'file:{database.resolve()}?mode=ro', uri=True) as db:
        valid_ids = {row[0] for row in db.execute('SELECT id FROM records')}
        edges = list(db.execute("SELECT source,target,id FROM edges WHERE predicate='requires'"))
        for arm in ('typed', 'bm25'):
            receipt = json.loads((output / f'{arm}.json').read_text())
            assert receipt['corpus_sha256'] == digest(database)
            assert receipt['questions_sha256'] == digest(questions_path)
            assert receipt['record_limit'] == 8 and receipt['model_calls'] == receipt['model_tokens'] == 0
            assert {r['id'] for r in receipt['responses']} == set(questions) == set(keys)
            for response in receipt['responses']:
                retrieved, cited = set(response['retrieved_ids']), set(response['evidence_ids'])
                assert len(retrieved) == len(response['retrieved_ids']) <= 8
                assert cited <= retrieved <= valid_ids
                query = questions[response['id']]['query']
                answer = keys[response['id']]['answer']
                subject, kind = query['subject'], query['type']
                if kind == 'direct_prerequisites':
                    assert answer == sorted(target for source, target, _ in edges if source == subject)
                elif kind == 'claim':
                    assert answer == db.execute('SELECT verdict FROM claims WHERE id=?', (subject,)).fetchone()[0]
                elif kind == 'source_attribution':
                    sources = db.execute('SELECT source_id FROM citations WHERE record_id=?', (subject,))
                    assert answer == sorted(row[0] for row in sources)
                elif kind == 'prerequisite':
                    reachable = {subject}
                    for _ in range(len(edges)):
                        reachable |= {target for source, target, _ in edges if source in reachable}
                    assert (query['target'] in reachable) == answer
                    if response['answer'] is True:
                        reachable = {subject}
                        for _ in range(len(cited)):
                            reachable |= {target for source, target, eid in edges
                                          if source in reachable and eid in cited}
                        assert query['target'] in reachable
            print(f'X-14 {output.name} {arm}: independent facts, paths and budgets passed')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('pilot_output', type=Path, help='directory containing corpus, repeat, dev and held')
    parser.add_argument('--validation-output', type=Path, help='optional v2 output directory')
    args = parser.parse_args()
    project = Path(__file__).resolve().parents[3]
    check_world(args.pilot_output)
    x14 = project / 'experiments/X-14'
    check_retrieval(args.pilot_output / 'dev', x14 / 'development/questions.jsonl',
                    x14 / 'development/answer-key.jsonl')
    check_retrieval(args.pilot_output / 'held', x14 / 'held-out-questions.jsonl',
                    x14 / 'sealed/answer-key.jsonl')
    if args.validation_output:
        check_retrieval(args.validation_output, x14 / 'validation/questions.jsonl',
                        x14 / 'validation/sealed/answer-key.jsonl')


if __name__ == '__main__':
    main()
