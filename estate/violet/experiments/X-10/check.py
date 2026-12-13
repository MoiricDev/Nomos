#!/usr/bin/python3
"""Independently replay the selected worlds and verify the closed-form fault outcomes."""

import argparse
from collections import Counter, defaultdict
from hashlib import sha256
import json
from pathlib import Path

METHODS = ("arrival_order", "indexed", "scoped")
EVALUATOR_SHA256 = "39700aac2ab6817df1407e543f83cca66839837cb21592ebe741afceb005e497"


def step(world, limit, location, latent, command):
    if world == "rotor":
        speed = (latent + 1) % 3 if command == "turn" else 0 if command == "brake" else latent
        return [(location + speed) % (limit + 1), speed]
    if world == "escrow":
        if command == "deposit":
            return [location, min(latent + 1, 2)]
        return [min(limit, location + latent) if command == "commit" else location, 0]
    if world == "reservoir":
        if command == "reverse":
            return [location, 1 - latent]
        requested = {"raise": 1, "take": -1}[command]
        return [max(0, min(location + (requested if latent == 0 else -requested), limit)), latent]
    raise ValueError(f"invalid world {world}")


def independently_expected(corpus):
    groups = defaultdict(list)
    for row in map(json.loads, corpus.splitlines()):
        payload = row["payload"]
        if row["split"] == "long_horizon" and row["canonical_actions"] == payload["actions"]:
            if payload["object"].endswith("-primary"):
                groups[row["group"]].append(row)
    assert len(groups) == 162
    expected = {}
    for group, choices in groups.items():
        row = sorted(choices, key=lambda item: item["replay"])[0]
        world, capacity, shifted = row["family"]
        assert shifted is False
        trace = [row["replay"][0]]
        for command in row["canonical_actions"]:
            trace.append(step(world, capacity, *trace[-1], command))
        assert trace == row["replay"]
        changed = trace[3][0] != trace[4][0]
        truth = 4 * changed
        contrary = 4 - truth
        answers = {
            "clean": ([True, True, True], truth, truth, truth),
            "reordered": ([True, True, True], 5 * changed, truth, truth),
            "missing_command": ([True, False, True], 3 * changed, None if changed else 0, None),
            "missing_effect": ([True, True, False], None, None, None),
            "correction": ([True, True, True], contrary, truth, truth),
            "lost_correction": ([True, True, False], contrary, contrary, None),
            "missing_close": ([False, True, False], truth, truth, None),
        }
        for scenario, (conf, *verdicts) in answers.items():
            expected[(group, scenario)] = {"group": group, "scenario": scenario, "truth": truth,
                                           "confidence": conf, **dict(zip(METHODS, verdicts, strict=True))}
    return expected


def independently_tally(rows, method, selected):
    counts = Counter({name: 0 for name in ("accepted", "true_change_cases", "no_change_cases", "unknown",
                                           "correct", "false_change", "false_no_change", "wrong_command",
                                           "false_claims")})
    counts["cases"] = len(rows)
    for row in rows:
        truth = row["truth"]
        counts["true_change_cases" if truth else "no_change_cases"] += 1
        verdict = row[method] if (row["group"], row["scenario"]) in selected else None
        if verdict is None:
            counts["unknown"] += 1
            continue
        counts["accepted"] += 1
        if verdict == truth:
            counts["correct"] += 1
        else:
            counts["false_claims"] += 1
            if verdict == 0:
                counts["false_no_change"] += 1
            elif truth == 0:
                counts["false_change"] += 1
            else:
                counts["wrong_command"] += 1
    return dict(counts)


def verify_report(reported, expected):
    for scenario, scores in [(None, reported["overall"]), *reported["scenarios"].items()]:
        rows = [row for row in expected.values() if scenario is None or row["scenario"] == scenario]
        scoped_count = sum(row["scoped"] is not None for row in rows)
        for method in METHODS:
            eligible = [row for row in rows if row[method] is not None]
            natural = {(row["group"], row["scenario"]) for row in eligible}
            ranked = sorted(eligible, key=lambda row: (tuple(not flag for flag in row["confidence"]),
                                                        row["group"], row["scenario"]))
            assert len(ranked) >= scoped_count
            selected = {(row["group"], row["scenario"]) for row in ranked[:scoped_count]}
            assert scores[method]["natural"] == independently_tally(rows, method, natural)
            assert scores[method]["matched"] == independently_tally(rows, method, selected)
            joined = "".join(f"{group}/{condition}\n" for group, condition in sorted(selected))
            assert scores[method]["matched_selection_sha256"] == sha256(joined.encode()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evaluator", type=Path)
    parser.add_argument("artifacts", type=Path)
    args = parser.parse_args()
    corpus = args.evaluator.read_bytes()
    assert sha256(corpus).hexdigest() == EVALUATOR_SHA256
    expected = independently_expected(corpus)
    records = [json.loads(line) for line in (args.artifacts / "decisions.jsonl").read_text().splitlines()]
    actual = {(row["group"], row["scenario"]): row for row in records}
    assert len(records) == len(actual) == len(expected)
    assert actual == expected
    report = json.loads((args.artifacts / "report.json").read_text())
    assert report["schema"] == 1 and report["evaluator_sha256"] == EVALUATOR_SHA256
    assert set(report["scenarios"]) == {name for _, name in expected}
    verify_report(report, expected)
    print(f"Independently replayed {len(expected)} cases and verified every outcome and matched tally.")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("run the independent verifier with checks enabled")
    main()
