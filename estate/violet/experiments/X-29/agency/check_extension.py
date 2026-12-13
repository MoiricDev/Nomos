"""Read the frozen CausalWorld and DreamCoder development results."""

import argparse
import json
import math
from pathlib import Path


def causalworld(observations):
    settings, *pairs = observations
    assert settings == {
        "python": "3.9.25",
        "gym": "0.17.2",
        "numpy": "1.23.5",
        "bullet_api": 202010061,
    }
    assert len(pairs) == 4
    assert {(row["coordinate"], row["seed"]) for row in pairs} == {
        ("cartesian", 0),
        ("cartesian", 1),
        ("cylindrical", 0),
        ("cylindrical", 1),
    }
    for row in pairs:
        sham, treatment = [row["pair"][arm] for arm in ("sham", "intervention")]
        assert sham["before"] == treatment["before"]
        bounded_coordinates = row["coordinate"] == "cylindrical"
        for arm in (sham, treatment):
            assert arm["observation_is_finite"]
            assert arm["applied"] is bounded_coordinates
            assert arm["before"]["tool_block"] == arm["after"]["tool_block"] == [0, 0, 0.0325]
            assert arm["before"]["goal_block"] == [0, 0, 0.15]
        assert sham["after"]["goal_block"] == [0, 0, 0.15]
        target = [0, 0, 0.1 if bounded_coordinates else 0.15]
        assert treatment["after"]["goal_block"] == target
        displacement = math.dist(treatment["before"]["goal_block"], target)
        assert math.isclose(displacement, 0.05 if bounded_coordinates else 0)
    return {"pairs": 4, "cartesian_rejected_pairs": 2, "cylindrical_matching_pairs": 2}


def dreamcoder(observations, fixture):
    tasks = json.loads(fixture.read_text())[:8]
    rows = [row for row in observations if "task" in row]
    assert len(rows) == len(tasks) == 8
    assert [row["task"] for row in rows] == [task["name"] for task in tasks]

    # Verify the two recorded programs with direct arithmetic over the released
    # examples, independently of the released interpreter used by the replay.
    addends = {"(lambda $0)": 0, "(lambda (map (lambda (+ $0 1)) $0))": 1}
    for row, task in zip(rows[:2], tasks):
        addend = addends[row["program"]]
        assert row["task"] == f"add-k with k={addend}"
        assert row["frontier_size"] > 0 and row["training_exact"] and row["suffix_exact"]
        assert len(task["examples"]) == 15
        assert all([item + addend for item in ex["i"]] == ex["o"] for ex in task["examples"])
    assert all(row["frontier_size"] == 0 for row in rows[2:])

    additions, = [row["new_productions"] for row in observations if "new_productions" in row]
    assert additions == []
    rewritten = [row for row in observations if "rewritten_task" in row]
    assert [row["rewritten_task"] for row in rewritten] == [task["name"] for task in tasks[:2]]
    for row, task in zip(rewritten, tasks):
        assert row["suffix_exact"]
        addend = addends[row["program"]]
        assert all([item + addend for item in ex["i"]] == ex["o"] for ex in task["examples"][10:])
    return {
        "tasks": len(rows),
        "suffix_valid": len(addends),
        "empty_frontiers": 6,
        "added_productions": len(additions),
        "rewritten_suffix_valid": len(rewritten),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lane", choices=["causalworld", "dreamcoder"])
    parser.add_argument("result", type=Path)
    parser.add_argument("fixture", nargs="?", type=Path)
    args = parser.parse_args()
    observations = [json.loads(line) for line in args.result.read_text().splitlines()]
    if args.lane == "causalworld":
        result = causalworld(observations)
    else:
        if args.fixture is None:
            parser.error("DreamCoder requires the released list_tasks.json")
        result = dreamcoder(observations, args.fixture)
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
