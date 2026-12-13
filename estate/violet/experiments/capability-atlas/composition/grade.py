"""Independently grade frozen Maze-Hard proposals and decisions."""
from collections import Counter, deque
import csv
from dataclasses import dataclass
import json
from pathlib import Path

from launch import ARCHIVE, DATA, DATA_SHA256, HERE, TOKEN, native_runner, read_tsv

METHODS = ("hrm_update_4", "ebr_only", "constraint_rule", "gated_ebr", "breadth_first_search")
METRICS = ("exact", "structural", "shortest")


@dataclass(frozen=True)
class Grade:
    exact: bool
    structural: bool
    shortest: bool


def adjacent(cell):
    y, x = divmod(cell, 30)
    # Deliberately differs from the standalone solver's tie ordering.
    for dy, dx in ((0, 1), (1, 0), (-1, 0), (0, -1)):
        if 0 <= y + dy < 30 and 0 <= x + dx < 30:
            yield (y + dy) * 30 + x + dx


def reachable(allowed, start):
    pending = deque([start])
    distance = {start: 0}
    while pending:
        cell = pending.popleft()
        for neighbor in adjacent(cell):
            if neighbor in allowed and neighbor not in distance:
                distance[neighbor] = distance[cell] + 1
                pending.append(neighbor)
    return distance


def judge(board, answer, candidate, start, end, optimum):
    if candidate is None:
        return Grade(False, False, False)
    exact = candidate == answer
    retokens = {i for i, (before, after) in enumerate(zip(board, candidate, strict=True)) if before != after}
    if any((board[i], candidate[i]) != ("2", "5") for i in retokens):
        return Grade(exact, False, False)
    support = retokens | {start, end}
    degrees_ok = all(sum(neighbor in support for neighbor in adjacent(i)) ==
                     (1 if i in {start, end} else 2) for i in support)
    structural = degrees_ok and len(reachable(support, start)) == len(support)
    return Grade(exact, structural, structural and len(support) - 1 == optimum)


def official_rows():
    if native_runner.sha(DATA) != DATA_SHA256:
        raise ValueError("official test.csv changed")
    with DATA.open(newline="") as stream:
        rows = list(csv.DictReader(stream))
    return [(f"maze_hard-{i:06}", rows[i]["question"].translate(TOKEN),
             rows[i]["answer"].translate(TOKEN)) for i in range(128, 140)]


def score():
    filenames = ("cases.tsv", "hrm.tsv", "ebr.tsv", "selections.tsv", "answers.tsv")
    cases, proposals, scores, selections, answers = [read_tsv(ARCHIVE / name) for name in filenames]
    counts = {name: Counter() for name in (*METHODS, "oracle", *(f"update_{i}" for i in range(1, 5)))}
    pairs = {name: Counter() for name in METHODS if name != "gated_ebr"}
    variation = Counter()
    per_case = []
    for case, offered, raw, chosen, reference, official in zip(
        cases, proposals, scores, selections, answers, official_rows(), strict=True
    ):
        case_id, board = case
        _, answer = reference
        if any(row[0] != case_id for row in (offered, raw, chosen, reference)) or official != (case_id, board, answer):
            raise ValueError("candidate, frozen reference or official input association differs")
        grids = offered[1:]
        energies = list(map(float, raw[1:]))
        start, end = board.index("3"), board.index("4")
        optimum = reachable({i for i, token in enumerate(board) if token != "1"}, start)[end]
        outcomes = [judge(board, answer, grid, start, end, optimum) for grid in grids]
        if not judge(board, answer, answer, start, end, optimum).shortest:
            raise ValueError(f"official target is not a structurally valid shortest path: {case_id}")
        legal = [i for i, outcome in enumerate(outcomes, 1) if outcome.structural]
        variation["with_distinct_grids"] += len(set(grids)) > 1
        variation["with_distinct_structurally_legal_grids"] += len({grids[i - 1] for i in legal}) > 1
        variation["with_exact_and_inexact_proposals"] += len({outcome.exact for outcome in outcomes}) > 1
        variation["with_exact_and_inexact_structurally_legal_proposals"] += (
            len({outcomes[i - 1].exact for i in legal}) > 1
        )
        ranked = min(range(1, 5), key=lambda depth: (energies[depth - 1], depth))
        gated = min(legal, key=lambda depth: (energies[depth - 1], -depth), default=0)
        chosen_updates = list(map(int, chosen[1:5]))
        if chosen_updates != [4, ranked, max(legal, default=0), gated]:
            raise ValueError(f"independent decisions differ from frozen selections: {case_id}")
        choices = [grids[depth - 1] if depth else None for depth in chosen_updates] + [chosen[5]]
        judged = dict(zip(METHODS, [judge(board, answer, grid, start, end, optimum) for grid in choices], strict=True))
        if not judged["breadth_first_search"].shortest:
            raise ValueError(f"standalone BFS did not produce a shortest path: {case_id}")
        for name, outcome in (*judged.items(), *((f"update_{i}", outcome) for i, outcome in enumerate(outcomes, 1))):
            for metric in METRICS:
                counts[name][metric] += getattr(outcome, metric)
        for method, choice in zip(METHODS, choices, strict=True):
            counts[method]["abstentions"] += choice is None
        for metric in METRICS:
            counts["oracle"][metric] += any(getattr(o, metric) for o in outcomes)
        for name, counter in pairs.items():
            delta = int(judged["gated_ebr"].exact) - int(judged[name].exact)
            counter[{1: "wins", 0: "ties", -1: "losses"}[delta]] += 1
        per_case.append({
            "id": case_id, "shortest_path_edges": optimum, "energy_by_update": energies,
            "proposal_grades": [vars(outcome) for outcome in outcomes],
            "picked_update": dict(zip(METHODS[:4], [depth or None for depth in chosen_updates], strict=True)),
            "selection_grades": {name: vars(outcome) for name, outcome in judged.items()},
        })
    if len(per_case) != 12:
        raise ValueError("incorrect denominator")
    return len(per_case), counts, pairs, variation, per_case


def main():
    denominator, counts, pairs, variation, per_case = score()
    archive_files = ("cases.tsv", "hrm.tsv", "ebr.tsv", "rank-input.tsv", "selections.tsv", "answers.tsv",
                     "cases.worker.json", "hrm.run.json", "hrm.worker.json", "hrm.stderr",
                     "ebr.run.json", "ebr.worker.json", "ebr.stderr", "select.worker.json")
    costs = {}
    for name in ("hrm", "ebr", "select"):
        worker = json.loads((ARCHIVE / f"{name}.worker.json").read_text())
        costs[name] = {key: worker[key] for key in ("elapsed_seconds", "memory_peak_bytes", "source_revision")}
    result = {
        "protocol": native_runner.sha(HERE / "protocol.md"),
        "data": {"revision": "549754de3d67eebe57b6b22c7d226b9412d55b07", "sha256": DATA_SHA256,
                 "split": "test", "zero_based_rows": list(range(128, 140))},
        "denominator": denominator, "endpoint": "exact native grid equality",
        "incremental_energy_value_detected": all(pairs[name]["wins"] > pairs[name]["losses"]
                                                  for name in ("hrm_update_4", "constraint_rule")),
        "counts": counts,
        "gated_ebr_against": {name: {key: counter[key] for key in ("wins", "losses", "ties")}
                              for name, counter in pairs.items()},
        "variation": variation,
        "checkpoints": {
            name: {key: record[key] for key in ("checkpoint_revision", "implementation_revision", "artifact_sha256")}
            for name in ("hrm", "ebr")
            for record in [json.loads((ARCHIVE / f"{name}.run.json").read_text())]
        },
        "worker_cost": costs,
        "archive_sha256": {name: native_runner.sha(ARCHIVE / name) for name in archive_files},
        "scorer_sha256": native_runner.sha(Path(__file__)),
        "per_case": per_case,
    }
    native_runner.write_frozen(ARCHIVE / "result.json",
                               (json.dumps(result, indent=2, sort_keys=True) + "\n").encode())


if __name__ == "__main__":
    main()
