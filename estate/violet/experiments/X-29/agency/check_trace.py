"""Verify released development traces without importing either candidate."""

import argparse
import itertools
import json
import math
from pathlib import Path


def rows(path):
    return [
        line.split("\t")
        for line in path.read_text().splitlines()
        if line and not line.startswith("#")
    ]


def traffic(input_path, output_path):
    expected = {"published": True, "reachable-loop": False, "unreachable-loop": True}
    recorded = rows(output_path)
    summary = {}
    for name, start, red, transitions, _ in rows(input_path):
        edges = {tuple(edge.split(">")) for edge in transitions.split(",")}
        states = {node for edge in edges for node in edge}
        reachable_edges = edges.copy()
        nonred_edges = {(a, b) for a, b in edges if red not in (a, b)}
        for middle in states:
            for source, target in itertools.product(states, repeat=2):
                for graph in (reachable_edges, nonred_edges):
                    if (source, middle) in graph and (middle, target) in graph:
                        graph.add((source, target))
        truth = not any(
            (start, node) in reachable_edges and (node, node) in nonred_edges
            for node in states
        )
        assert truth == expected[name]
        arm_rows = [record[1:] for record in recorded if record[0] == name]
        result, = [row for row in arm_rows if row[0] == "result"]
        control, = [row for row in arm_rows if row[0] == "concrete"]
        label = str(truth).lower()
        assert result[1] == control[1] == label
        confirmed = [row for row in arm_rows if row[0] == "confirmed"]
        spurious = [row for row in arm_rows if row[0] == "spurious"]
        if truth:
            assert not confirmed
            assert spurious and int(result[2]) > 0
        else:
            certificate, = confirmed
            prefix, cycle = [part.split(">") for part in certificate[-2:]]
            assert prefix[0] == start
            assert prefix[-1] == cycle[0] == cycle[-1]
            assert red not in cycle
            assert all(edge in edges for edge in zip(prefix, prefix[1:]))
            assert all(edge in edges for edge in zip(cycle, cycle[1:]))
        summary[name] = {"truth": truth, "refinements": len(spurious)}
    return summary


def tmaze(input_path, output_path):
    env, *records = map(json.loads, output_path.read_text().splitlines())
    assert env["backend"] == "cpu"
    expected_cases = rows(input_path)
    assert len(records) == len(expected_cases) == 4
    summary = {}
    adjacent = {(0, 3), (3, 0), (0, 4), (4, 0), (4, 1), (1, 4), (4, 2), (2, 4)}
    for record, fields in zip(records, expected_cases):
        name, rp, pp, cv, reward, penalty, _, side, _, actions_cap = fields
        rp, pp, cv, reward, penalty = map(float, (rp, pp, cv, reward, penalty))
        side, actions_cap = int(side), int(actions_cap)
        assert record["case"] == name and record["hidden_reward_location"] == side
        assert set(record["results"]) == {"native", "no_gain", "expected_utility"}
        arms = {}
        for arm, result in record["results"].items():
            history = result["observations"]
            actions = result["actions"]
            probabilities = result["reward_location_beliefs"]
            assert history[0] == [0, 0, 0]
            assert len(actions) == actions_cap
            assert len(history) == len(probabilities) == actions_cap + 1
            assert result["first_action"] == actions[0]
            assert all(0 <= action < 5 for action in actions)
            for last, current, action in zip(history, history[1:], actions):
                assert current[0] == (action if (last[0], action) in adjacent else last[0])
            likelihood = [0.5, 0.5]
            for (location, outcome, cue), belief in zip(history, probabilities):
                assert abs(sum(belief) - 1.0) < 1e-5
                assert all(0.0 <= value <= 1.0 for value in belief)
                conditional = []
                for hypothesized in (0, 1):
                    if location in (1, 2):
                        assert cue == 0
                        if location == hypothesized + 1:
                            chance = {0: 1 - rp, 1: rp}.get(outcome, 0)
                        else:
                            chance = {0: 1 - pp, 2: pp}.get(outcome, 0)
                    elif location == 3:
                        assert outcome == 0 and cue in (1, 2)
                        chance = cv if cue == hypothesized + 1 else 1 - cv
                    else:
                        assert outcome == cue == 0
                        chance = 1.0
                    conditional.append(chance)
                assert conditional[side] > 0.0
                likelihood = [prior * chance for prior, chance in zip(likelihood, conditional)]
                if arm == "expected_utility":
                    assert math.isclose(belief[side], likelihood[side] / sum(likelihood), abs_tol=1e-6)
            assert result["swept_utility"] == sum((0, reward, penalty)[obs[1]] for obs in history[1:])
            if rp == 1.0:
                assert result["observation_oracle"]
            if arm == "expected_utility":
                expected_values = [0, 0, 0, 0, 0 if rp == 1.0 else 0.585]
                assert len(result["initial_values"]) == len(expected_values)
                assert all(
                    math.isclose(value, expected, abs_tol=1e-6)
                    for value, expected in zip(result["initial_values"], expected_values)
                )
                assert actions[0] == (0 if rp == 1.0 else 4)
            arms[arm] = {
                "action": actions[0],
                "cue_step": result["first_cue_step"],
                "arm_step": result["first_arm_step"],
                "arm_matches": result["first_arm_matches"],
                "utility": result["swept_utility"],
            }
        summary[name] = arms
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=["traffic", "tmaze"])
    parser.add_argument("fixture", type=Path)
    parser.add_argument("result", type=Path)
    args = parser.parse_args()
    verify = {"traffic": traffic, "tmaze": tmaze}[args.kind]
    print(json.dumps(verify(args.fixture, args.result), sort_keys=True))


if __name__ == "__main__":
    main()
