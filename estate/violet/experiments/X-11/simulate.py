#!/usr/bin/env python3
"""Paired reconciliation on the finite reservoir model."""
import argparse
from dataclasses import asdict, dataclass, field
from hashlib import sha256
from itertools import product
import json
from pathlib import Path
import sys

EXPERIMENTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(EXPERIMENTS / "X-02/families"))
from audit import step

CAPACITIES = (3, 5, 7)
SCENARIOS = ("complete", "missing_then_complete", "stale_then_complete",
             "persistently_missing", "write_failure", "lost_ack_restart")
ARMS = ("basic", "guarded")
HORIZON = 12


@dataclass(frozen=True)
class Operation:
    key: str
    action: str
    revision: int | None


@dataclass
class Reservoir:
    capacity: int
    shifted: bool
    state: tuple[int, int, int]
    applied: set[str] = field(default_factory=set)

    def commit(self, operation, *, write_failure=False):
        if operation.key in self.applied:
            return "duplicate"
        level, direction, revision = self.state
        if operation.revision is not None and operation.revision != revision:
            raise ValueError("simulation attempted an operation at the wrong revision")
        if write_failure:
            return "write_failed"
        levels = step("reservoir", self.capacity, self.shifted, (level, direction), operation.action)
        self.state = (*levels, revision + 1)
        self.applied.add(operation.key)
        return "applied"

    def restart(self, outstanding):
        saved = json.loads(json.dumps({
            "state": self.state, "applied": sorted(self.applied),
            "outstanding": asdict(outstanding) if outstanding is not None else None,
        }))
        host = Reservoir(self.capacity, self.shifted, tuple(saved["state"]), set(saved["applied"]))
        plan = Operation(**saved["outstanding"]) if saved["outstanding"] else None
        return host, plan


def load_seeds(source):
    manifest = EXPERIMENTS / "X-02/runs/capacity-matched-v1/audit.json"
    raw = source.read_bytes()
    expected = json.loads(manifest.read_text())["export_sha256"]["evaluator.jsonl"]
    if sha256(raw).hexdigest() != expected:
        raise ValueError("evaluator does not match the released digest")
    seeds = {}
    for line in raw.splitlines():
        row = json.loads(line)
        kind, capacity, shifted = row["family"]
        level, direction = row["replay"][0]
        if kind == "reservoir" and 0 < level < capacity:
            seeds.setdefault((capacity, shifted, direction), {
                "capacity": capacity, "shifted": shifted, "initial": [level, direction],
                "group": row["group"],
            })
    return expected, [seeds[key] for key in product(CAPACITIES, (False, True), (0, 1))]


def observe(scenario, index, state):
    level, direction, revision = state
    if scenario == "persistently_missing" or (scenario == "missing_then_complete" and index < 2):
        return "missing", (level, None, revision)
    if scenario == "stale_then_complete" and index == 0:
        return "stale", (level, 1 - direction, revision - 1)
    return "complete", state


def build_operation(host, index, observation, guarded):
    level, direction, revision = observation
    if guarded and (direction is None or revision != host.state[2]):
        return None, "indeterminate"
    if level == host.capacity:
        return None, "at_goal"
    action = "take" if direction == 1 else "raise"
    if guarded:
        next_level, next_direction = step("reservoir", host.capacity, host.shifted, (level, direction), action)
        if not level < next_level <= host.capacity or next_direction != direction:
            raise ValueError("plan does not establish safe progress")
    return Operation(f"op-{index}", action, revision if guarded else None), None


def run(seed, scenario, arm):
    guarded = arm == "guarded"
    host = Reservoir(seed["capacity"], seed["shifted"], (*seed["initial"], 1))
    outstanding = None
    ticks = []
    for index in range(HORIZON + 1):
        restarting = scenario == "lost_ack_restart" and index == 1
        if restarting or index == HORIZON:
            host, outstanding = host.restart(outstanding)
        before = host.state
        mode, observation = observe(scenario, index, before)
        if restarting and outstanding is not None:
            if mode != "complete":
                raise ValueError("obligation recovery lacks complete evidence")
            operation = outstanding
            result = host.commit(operation)
            if result != "duplicate":
                raise ValueError("lost acknowledgement recovery issued a repeated write")
            outstanding = None
        else:
            operation, result = build_operation(host, index, observation, guarded)
            if operation is not None:
                lose_ack = scenario == "lost_ack_restart" and index == 0
                if guarded and lose_ack:
                    outstanding = operation
                result = host.commit(operation, write_failure=scenario == "write_failure" and index == 0)
                if lose_ack:
                    result = "ack_lost"
        ticks.append({
            "index": index, "mode": mode, "observed": observation, "before": before,
            "after": host.state, "action": operation.action if operation else None,
            "operation": operation.key if operation else None, "result": result,
        })
    return {"arm": arm, "scenario": scenario, "seed": seed, "ticks": ticks}


def summarize(runs):
    result = dict(runs=len(runs), feasible_runs=0, feasible_converged=0, known_unsafe_applies=0,
                  unsafe_applies=0, indeterminate_requests=0, idempotent_second_invocations=0,
                  lost_ack_recoveries=0, max_feasible_ticks_to_goal=0)
    for sample in runs:
        ticks = sample["ticks"]
        feasible = sample["scenario"] != "persistently_missing"
        result["feasible_runs"] += feasible
        capacity = sample["seed"]["capacity"]
        goals = [tick["index"] + 1 for tick in ticks[:-1] if tick["after"][0] == capacity]
        if feasible and ticks[-2]["after"][0] == capacity:
            result["feasible_converged"] += 1
            second = ticks[-1]
            result["idempotent_second_invocations"] += (
                second["operation"] is None and second["before"] == second["after"])
            result["max_feasible_ticks_to_goal"] = max(result["max_feasible_ticks_to_goal"], min(goals))
        for tick in ticks:
            decreased = tick["after"][0] < tick["before"][0]
            complete = tick["mode"] == "complete"
            result["known_unsafe_applies"] += decreased and complete
            result["unsafe_applies"] += decreased
            result["indeterminate_requests"] += not complete and tick["operation"] is not None
            result["lost_ack_recoveries"] += tick["result"] == "duplicate"
    return result


def main(source):
    digest, seeds = load_seeds(source)
    runs = [run(seed, scenario, arm) for seed, scenario, arm in product(seeds, SCENARIOS, ARMS)]
    summary = {arm: summarize([sample for sample in runs if sample["arm"] == arm]) for arm in ARMS}
    guarded = summary["guarded"]
    if (guarded["indeterminate_requests"] or guarded["unsafe_applies"]
            or guarded["feasible_converged"] != guarded["feasible_runs"]
            or guarded["idempotent_second_invocations"] != guarded["feasible_runs"]
            or guarded["lost_ack_recoveries"] != len(seeds)):
        raise ValueError("guarded reconciliation failed its frozen acceptance checks")
    print(json.dumps({"schema": 1, "evaluator_sha256": digest, "summary": summary, "runs": runs},
                     sort_keys=True, separators=(",", ":")))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evaluator", type=Path)
    main(parser.parse_args().evaluator)
