"""Freeze public candidate paths, then independently count their realizations."""

import argparse
from collections import Counter, defaultdict
from fractions import Fraction
from hashlib import sha256
from itertools import product
import json
import os
from pathlib import Path
from statistics import quantiles
import subprocess
import sys

HERE = Path(__file__).resolve().parent
FAMILIES = HERE.parents[1] / "X-02/families"
sys.path.insert(0, str(FAMILIES))
from audit import MECHANISMS, step
from fixtures.reference import reference_step

CAPACITIES = (3, 5, 7)
PROGRAMS = tuple(product(range(3), repeat=3))


def encoded(row):
    return json.dumps(row, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def digest(data):
    return sha256(data).hexdigest()


def draw(domain, *fields):
    return sha256(encoded([domain, *fields])).digest()


def save(path, data):
    with path.open("xb") as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    path.chmod(0o400)
    return digest(data)


def replay(transition, world, shifted, state, program):
    mechanism, capacity = world
    actions = MECHANISMS[mechanism]["actions"]
    observed = []
    for action in program:
        state = transition(mechanism, capacity, shifted, state, actions[action])
        observed.append(state[0])
    return tuple(observed), state


def possible_starts(world, level, prefix, transition):
    mechanism, _ = world
    found = defaultdict(list)
    for shifted, hidden in product((False, True), MECHANISMS[mechanism]["hidden"]):
        visible, end = replay(transition, world, shifted, (level, hidden), prefix)
        found[visible].append((shifted, end))
    return found


def edges(world, transition):
    mechanism, cap = world
    table = defaultdict(Counter)
    for level, action, shifted, hidden in product(
        range(cap + 1), range(3), (False, True), MECHANISMS[mechanism]["hidden"]
    ):
        visible, _ = replay(transition, world, shifted, (level, hidden), [action])
        table[level, action][visible[0]] += 1
    return table


def local_paths(table, start, program):
    if not program:
        yield ()
        return
    for visible in sorted(table[start, program[0]]):
        for tail in local_paths(table, visible, program[1:]):
            yield (visible, *tail)


def options(world, table, ident, current, goal, support):
    ordered = []
    hard = []
    for program in PROGRAMS:
        jointly_possible = {
            replay(step, world, shifted, state, program)[0] for shifted, state in support
        }
        legal = [(program, levels) for levels in local_paths(table, current, program)]
        possible = [row for row in legal if row[1] in jointly_possible and row[1][-1] == goal]
        impossible = [row for row in legal if row[1] not in jointly_possible and row[1][-1] == goal]
        if possible and impossible:
            first_hops = {levels[0] for levels in jointly_possible}
            close = [row for row in impossible if row[1][0] in first_hops] or impossible
            hard.append((min(possible, key=lambda row: draw("valid", ident, row)),
                         min(close, key=lambda row: draw("invalid", ident, row))))
        ordered.extend(legal)
    reserved = list(min(hard, key=lambda pair: draw("hard", ident, pair))) if hard else []
    fixed = set(reserved)
    for candidate in sorted(ordered, key=lambda row: draw("pool", ident, row)):
        if len(reserved) == 32:
            break
        if candidate not in fixed:
            reserved.append(candidate)
    return sorted(reserved, key=lambda row: draw("order", ident, row))


def public_rows():
    for mechanism, capacity in product(sorted(MECHANISMS), CAPACITIES):
        world = mechanism, capacity
        table = edges(world, step)
        for start, prefix in product(range(capacity + 1), PROGRAMS):
            for seen, support in sorted(possible_starts(world, start, prefix, step).items()):
                fields = world, start, prefix, seen
                ident = draw("X-06 v1 public history", fields).hex()
                goal = int.from_bytes(draw("X-06 v1 goal", fields), "big") % (capacity + 1)
                proposals = options(world, table, ident, seen[-1], goal, support)
                yield {
                    "id": ident, "mechanism": mechanism, "capacity": capacity,
                    "start": start, "prefix": {"actions": prefix, "seen": seen}, "goal": goal,
                    "proposals": [{"actions": p, "seen": v} for p, v in proposals],
                }


def run(binary, output):
    output.mkdir(mode=0o700)
    rows = b"".join(encoded(row) + b"\n" for row in public_rows())
    public_hash = save(output / "public.jsonl", rows)
    binary = binary.resolve(strict=True)
    binary_hash = digest(binary.read_bytes())
    worker = subprocess.run([
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
        "--ro-bind", "/usr", "/usr", "--symlink", "/usr/lib64", "/lib64",
        "--ro-bind", str(binary), "/entry", "--remount-ro", "/", "--chdir", "/", "--", "/entry",
    ], input=rows, capture_output=True, timeout=30)
    if worker.returncode or worker.stderr:
        save(output / "failure.log", worker.stderr)
        raise RuntimeError(f"native ranker failed with {worker.returncode}")
    if digest(binary.read_bytes()) != binary_hash:
        raise RuntimeError("ranker changed while executing")
    freeze = {"public_sha256": public_hash, "prediction_sha256": save(output / "predict.jsonl", worker.stdout),
              "binary_sha256": binary_hash}
    save(output / "freeze.json", encoded(freeze) + b"\n")


def match_claim(world, support, candidate):
    return [(shifted, state) for shifted, state in support
            if replay(reference_step, world, shifted, state, candidate["actions"])[0]
            == tuple(candidate["seen"])]


def approximate(table, start, candidate):
    probability = Fraction(1, 1)
    for action, visible in zip(candidate["actions"], candidate["seen"], strict=True):
        choices = table[start, action]
        probability *= Fraction(choices[visible], sum(choices.values()))
        start = visible
    return probability


def verify_witness():
    world = "reservoir", 3
    claims = [(3, 3, 3), (3, 2, 3)]
    prefix = (2, 2, 2)
    program = (0, 0, 0)
    for transition in (step, reference_step):
        table = edges(world, transition)
        assert all(row in set(local_paths(table, 2, program)) for row in claims)
        feasible = [replay(transition, world, shifted, state, program)[0]
                    for shifted, state in possible_starts(world, 2, prefix, transition)[(2, 2, 2)]]
        assert [feasible.count(row) for row in claims] == [2, 0]


def grade(output, result):
    verify_witness()
    freeze = json.loads((output / "freeze.json").read_bytes())
    data = {}
    for key, name in (("public_sha256", "public"), ("prediction_sha256", "predict")):
        raw = (output / f"{name}.jsonl").read_bytes()
        assert freeze[key] == digest(raw)
        data[name] = map(json.loads, raw.splitlines())
    tables = {world: edges(world, reference_step)
              for world in product(MECHANISMS, CAPACITIES)}
    coverage, totals = Counter(), defaultdict(Counter)
    clocks, ids = [], set()
    for row, answer in zip(data["public"], data["predict"], strict=True):
        ident = row["id"]
        assert ident == answer["id"] and ident not in ids
        ids.add(ident)
        world = row["mechanism"], row["capacity"]
        table = tables[world]
        prefix = row["prefix"]
        support = possible_starts(world, row["start"], prefix["actions"], reference_step)[tuple(prefix["seen"])]
        assert answer["support"] == len(support)
        matches = [match_claim(world, support, option) for option in row["proposals"]]
        goal_flags = [option["seen"][-1] == row["goal"] for option in row["proposals"]]
        counts = [len(value) if goal else 0 for value, goal in zip(matches, goal_flags, strict=True)]
        assert counts == answer["counts"]
        local = [approximate(table, prefix["seen"][-1], option) for option in row["proposals"]]
        assert all(local)
        end_of_goal = [index for index, flag in enumerate(goal_flags) if flag]
        independent = max(end_of_goal, key=local.__getitem__) if end_of_goal else None
        exact = counts.index(max(counts)) if max(counts) > 0 else None
        coverage["queries"] += 1
        coverage["candidate_scores"] += len(counts)
        coverage["locally_legal_but_globally_impossible"] += sum(not m for m in matches)
        coverage["unavailable_goal_in_pool"] += int(exact is None)
        coverage["max_support"] = max(coverage["max_support"], len(support))
        good_programs = {tuple(option["actions"]) for option, m, g in
                         zip(row["proposals"], matches, goal_flags, strict=True) if m and g}
        bad_programs = {tuple(option["actions"]) for option, m, g in
                        zip(row["proposals"], matches, goal_flags, strict=True) if not m and g}
        hard = bool(good_programs & bad_programs)
        coverage["matched_impossible_goal_claims"] += int(hard)
        if independent is not None and not matches[independent]:
            coverage["independent_selected_impossible"] += 1
        for shifted, state in support:
            counters = totals["shifted" if shifted else "regular"]
            counters["trials"] += 1
            counters["hard_trials"] += int(hard)
            for arm, pick in (("exact", exact), ("independent_edges", independent)):
                if pick is None:
                    continue
                feasible = replay(reference_step, world, shifted, state, row["proposals"][pick]["actions"])[0]
                hit = feasible == tuple(row["proposals"][pick]["seen"]) and goal_flags[pick]
                counters[arm] += hit
                counters[f"{arm}_hard"] += hit and hard
        coverage["alternative_choices_checked"] += len(counts)
        assert (counts[exact] if exact is not None else 0) == max(counts)
        assert type(answer["elapsed_ns"]) is int and answer["elapsed_ns"] >= 0
        clocks.append(answer["elapsed_ns"])
    assert coverage["matched_impossible_goal_claims"] > 0
    assert coverage["candidate_scores"] == coverage["alternative_choices_checked"]
    assert len(ids) == coverage["queries"]
    measured = {
        "schema": "violet-x06-finite-ranking-v1", "identity": freeze, "coverage": dict(coverage),
        "totals": {name: dict(count) for name, count in totals.items()},
        "p95_scorer_ns": quantiles(clocks, n=20, method="inclusive")[-1],
        "grader_sha256": digest(Path(__file__).read_bytes()),
        "world_fixture_sha256": digest((FAMILIES / "fixtures/worlds.json").read_bytes()),
        "reference_sha256": digest((FAMILIES / "fixtures/reference.py").read_bytes()),
    }
    save(result, json.dumps(measured, sort_keys=True, indent=2).encode() + b"\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("run", "grade"))
    parser.add_argument("output", type=Path)
    parser.add_argument("binary_or_grade", type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    if args.mode == "run":
        run(args.binary_or_grade, args.output)
    else:
        grade(args.output, args.binary_or_grade)


if __name__ == "__main__":
    main()
