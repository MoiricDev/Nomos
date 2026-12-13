#!/usr/bin/python3
"""Compare three causal views on deterministic faults from released transition traces."""

import argparse
from collections import defaultdict
from hashlib import sha256
import json
from pathlib import Path
from statistics import median
from time import perf_counter_ns
import tracemalloc

HERE = Path(__file__).resolve().parent
RELEASE = HERE.parent / "X-02/runs/capacity-matched-v1/audit.json"
TARGET = 4
UNKNOWN = None
NO_CHANGE = 0
SCENARIOS = (
    "clean", "reordered", "missing_command", "missing_effect",
    "correction", "lost_correction", "missing_close",
)


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def scenarios(replay):
    clean = [event for step in range(1, len(replay)) for event in (
        ("command", step, 1, step),
        ("effect", step, 1, replay[step][0] != replay[step - 1][0]),
    )]
    command = clean[6]
    effect = clean[7]
    following = clean[8]
    closure = ("close", TARGET, 1, None)
    yield "clean", clean + [closure]
    yield "reordered", clean[:6] + [following, effect, command] + clean[9:] + [closure]
    yield "missing_command", clean[:6] + clean[7:] + [closure]
    yield "missing_effect", clean[:7] + clean[8:] + [closure]
    correction = ("effect", TARGET, 2, effect[3])
    stale = ("effect", TARGET, 1, not effect[3])
    announced = ("close", TARGET, 2, None)
    yield "correction", clean[:7] + [correction, stale] + clean[8:] + [announced]
    yield "lost_correction", clean[:7] + [stale] + clean[8:] + [announced]
    yield "missing_close", clean


def released_cases(raw):
    groups = {}
    for line in raw.splitlines():
        record = json.loads(line)
        payload = record["payload"]
        if (record["split"] != "long_horizon" or payload["actions"] != record["canonical_actions"]
                or payload["object"] != payload["mechanism"] + "-primary"):
            continue
        group = record["group"]
        replay = record["replay"]
        if len(replay) != 9:
            raise ValueError("released long-horizon replay does not have eight transitions")
        groups[group] = min(groups.get(group, replay), replay)
    if len(groups) != 162:
        raise ValueError(f"expected 162 independent template groups, found {len(groups)}")
    return [(group, name, events, TARGET if replay[TARGET][0] != replay[TARGET - 1][0] else NO_CHANGE)
            for group, replay in sorted(groups.items()) for name, events in scenarios(replay)]


def arrival_order(events):
    previous = answer = UNKNOWN
    for kind, step, _revision, value in events:
        if kind == "command":
            previous = value
        if kind == "effect" and step == TARGET:
            answer = previous if value else NO_CHANGE
    return answer


def indexed(events):
    command = UNKNOWN
    latest = (0, UNKNOWN)
    for kind, step, revision, value in events:
        if step == TARGET:
            if kind == "command":
                command = value
            elif kind == "effect" and revision >= latest[0]:
                latest = (revision, value)
    if latest[1] is None:
        return UNKNOWN
    return command if latest[1] else NO_CHANGE


def scoped(events):
    commands, closes = set(), set()
    effects = defaultdict(set)
    for kind, step, revision, value in events:
        if step != TARGET:
            continue
        if kind == "command":
            commands.add(value)
        elif kind == "close":
            closes.add(revision)
        elif kind == "effect":
            effects[revision].add(value)
    if len(commands) != 1 or len(closes) != 1:
        return UNKNOWN
    accepted = effects.get(next(iter(closes)), ())
    if len(accepted) != 1:
        return UNKNOWN
    return next(iter(commands)) if next(iter(accepted)) else NO_CHANGE


METHODS = {"arrival_order": arrival_order, "indexed": indexed, "scoped": scoped}


def confidence(events):
    close = next((revision for kind, step, revision, _ in events if kind == "close" and step == TARGET), None)
    command_present = any(kind == "command" and step == TARGET for kind, step, _, _ in events)
    revision_present = any(kind == "effect" and step == TARGET and rev == close for kind, step, rev, _ in events)
    return (close is not None, command_present, revision_present)


def errors(rows, method, accepted=None):
    counts = dict(cases=len(rows), accepted=0, true_change_cases=0, no_change_cases=0,
                  unknown=0, correct=0, false_change=0, false_no_change=0, wrong_command=0)
    for row in rows:
        answer = row[method] if accepted is None or (row["group"], row["scenario"]) in accepted else UNKNOWN
        truth = row["truth"]
        counts["true_change_cases" if truth else "no_change_cases"] += 1
        if answer is UNKNOWN:
            counts["unknown"] += 1
            continue
        counts["accepted"] += 1
        if answer == truth:
            counts["correct"] += 1
        else:
            counts["wrong_command" if truth and answer else "false_no_change" if truth else "false_change"] += 1
    counts["false_claims"] = counts["accepted"] - counts["correct"]
    return counts


def compare(rows):
    target = sum(row["scoped"] is not UNKNOWN for row in rows)
    result = {}
    for method in METHODS:
        natural = errors(rows, method)
        if method == "scoped":
            matched = natural
            chosen = {(row["group"], row["scenario"]) for row in rows if row["scoped"] is not UNKNOWN}
        else:
            ordered = sorted((row for row in rows if row[method] is not UNKNOWN),
                             key=lambda row: (*(-int(value) for value in row["confidence"]),
                                              row["group"], row["scenario"]))
            if len(ordered) < target:
                raise ValueError("the control cannot match scoped claim coverage")
            chosen = {(row["group"], row["scenario"]) for row in ordered[:target]}
            matched = errors(rows, method, chosen)
        selection = "".join(f"{group}/{scenario}\n" for group, scenario in sorted(chosen))
        result[method] = {"natural": natural, "matched": matched,
                          "matched_selection_sha256": sha256(selection.encode()).hexdigest()}
    return result


def performance(cases):
    answer = {}
    inputs = [events for _, _, events, _ in cases]
    for name, evaluate in METHODS.items():
        elapsed = []
        for _ in range(5):
            start = perf_counter_ns()
            for events in inputs:
                evaluate(events)
            elapsed.append(perf_counter_ns() - start)
        tracemalloc.start()
        try:
            for events in inputs:
                evaluate(events)
            _current, peak = tracemalloc.get_traced_memory()
        finally:
            tracemalloc.stop()
        answer[name] = {"elapsed_ns": elapsed, "median_ns": median(elapsed), "incremental_peak_bytes": peak}
    return answer


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evaluator", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    raw = args.evaluator.read_bytes()
    digest = sha256(raw).hexdigest()
    if digest != json.loads(RELEASE.read_text())["export_sha256"]["evaluator.jsonl"]:
        raise ValueError("evaluator differs from released corpus")
    cases = released_cases(raw)
    args.output.mkdir(mode=0o700)
    decisions = [dict(group=group, scenario=name, truth=truth, confidence=confidence(events),
                      **{method: evaluate(events) for method, evaluate in METHODS.items()})
                 for group, name, events, truth in cases]
    with (args.output / "decisions.jsonl").open("x") as output:
        for row in decisions:
            output.write(json.dumps(row, sort_keys=True, separators=(",", ":")) + "\n")
    report = {"schema": 1, "evaluator_sha256": digest, "overall": compare(decisions),
              "scenarios": {name: compare([row for row in decisions if row["scenario"] == name])
                            for name in SCENARIOS}}
    write_json(args.output / "report.json", report)
    write_json(args.output / "performance.json", performance(cases))


if __name__ == "__main__":
    main()
