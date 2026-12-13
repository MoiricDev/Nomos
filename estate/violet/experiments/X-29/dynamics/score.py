"""Score frozen native output against independent public-development keys."""

import base64
from collections import deque
import json
import math
from pathlib import Path
import sys

import numpy as np

from prepare import MOVES


def read(path):
    return json.loads(path.read_text())


def route_bfs(open_cells, start, goal):
    queue = deque([(start, ())])
    visited = {start}
    while queue:
        point, route = queue.popleft()
        if point == goal:
            return list(route)
        for action, (dr, dc) in enumerate(MOVES):
            neighbor = (point[0] + dr, point[1] + dc)
            if neighbor in open_cells and neighbor not in visited:
                visited.add(neighbor)
                queue.append((neighbor, route + (action,)))
    raise ValueError("Disconnected maze")


def grade_route(route, benchmark, open_cells, start, goal, shortest):
    if len(route) != 100 or any(type(action) is not int or not 0 <= action < 5 for action in route):
        raise ValueError("Invalid maze action vector")
    row, col = start
    moves = 0
    for index, action in enumerate(route):
        if action == 4:
            if (row, col) != goal or any(later != 4 for later in route[index:]):
                break
            return {"exact": route == benchmark, "shortest": moves == shortest}
        dr, dc = MOVES[action]
        row, col = row + dr, col + dc
        moves += 1
        if (row, col) not in open_cells:
            break
    else:
        return {"exact": route == benchmark, "shortest": (row, col) == goal and moves == shortest}
    return {"exact": route == benchmark, "shortest": False}


def ctm(cases, fixtures):
    from PIL import Image

    scored = []
    keys = read(fixtures / "ctm-key.json")
    for case, key in zip(cases, keys, strict=True):
        assert case["id"] == key["id"] and 1 <= case["most_certain_tick"] <= 75
        with Image.open(fixtures / "ctm" / f"{case['id']}.png") as image:
            pixels = np.array(image)
        start, = map(tuple, np.argwhere((pixels == [255, 0, 0]).all(axis=-1)))
        goal, = map(tuple, np.argwhere((pixels == [0, 255, 0]).all(axis=-1)))
        open_cells = set(map(tuple, np.argwhere((pixels == 255).all(axis=-1)))) | {start, goal}
        route = route_bfs(open_cells, start, goal)
        reference = (route + [4] * 100)[:100]
        metrics = {name: grade_route(actions, key["route"], open_cells, start, goal, len(route))
                   for name, actions in (("bfs", reference), ("full", case["full"]),
                                         ("first", case["first"]))}
        scored.append({"id": case["id"], "source": key["source"], "bfs_length": len(route),
                       "most_certain_tick": case["most_certain_tick"], **metrics})
    totals = {name: {metric: sum(row[name][metric] for row in scored)
                     for metric in ("exact", "shortest")}
              for name in ("bfs", "full", "first")}
    return {"units": len(scored),
            "shortest_within_budget": sum(row["bfs_length"] <= 100 for row in scored),
            "totals": totals, "cases": scored}


def text(cases, fixtures, arm):
    scores = []
    keys = read(fixtures / f"{arm}-key.json")
    vocab = {"rwkv": 50277, "rwkv7": 65536, "mamba2": 50288,
             "mamba2-short": 50288, "xlstm": 50304}[arm]
    for case, key in zip(cases, keys, strict=True):
        assert case["id"] == key["id"]
        logits = {name: np.frombuffer(base64.b64decode(data, validate=True), dtype="<f4").astype(np.float64)
                  for name, data in case["logits"].items()}
        assert all(vec.shape == (vocab,) and np.isfinite(vec).all() for vec in logits.values())
        maxima = {name: int(vec.argmax()) for name, vec in logits.items()}
        target = key["target"]
        loss = {}
        for name, vec in logits.items():
            max_logit = float(vec[maxima[name]])
            loss[name] = float(np.log(np.exp(vec - max_logit).sum()) + max_logit - vec[target])
        scores.append({"id": case["id"], "source_row": key["row"], "target": target,
                       "top1": maxima, "nll": loss,
                       "carry_vs_unchunked_max_abs": float(np.max(np.abs(logits["carry"] - logits["unchunked"])))})
    names = ("carry", "reset", "unchunked")
    return {"units": len(scores),
            "top1": {name: sum(row["top1"][name] == row["target"] for row in scores) for name in names},
            "mean_nll": {name: math.fsum(row["nll"][name] for row in scores) / len(scores) for name in names},
            "carry_wins": sum(row["nll"]["carry"] < row["nll"]["reset"] for row in scores),
            "reset_wins": sum(row["nll"]["reset"] < row["nll"]["carry"] for row in scores),
            "carry_vs_unchunked_max_abs": max(row["carry_vs_unchunked_max_abs"] for row in scores),
            "carry_vs_unchunked_top1_agreement": sum(row["top1"]["carry"] == row["top1"]["unchunked"]
                                                    for row in scores),
            "cases": scores}


def cfc(cases, fixtures):
    metrics = ("cfc", "fixed", "ltc6", "ltc96")
    results = []
    for case, duration in zip(cases, read(fixtures / "cfc-input.json"), strict=True):
        assert case["duration"] == duration
        target = 0.75 - 0.375 * math.exp(-2 * duration)
        results.append({"duration": duration, "exact": target, **case, "abs_error": {
            name: abs(case[name] - target) for name in metrics
        }})
    return {"units": len(results), "max_abs_error": {
        name: max(row["abs_error"][name] for row in results) for name in metrics
    }, "ltc_refinement_non_worse": sum(row["abs_error"]["ltc96"] <= row["abs_error"]["ltc6"]
                                       for row in results), "cases": results}


def main():
    arm, predictions, fixtures = sys.argv[1:]
    cases = read(Path(predictions))
    assert len(cases) == (2 if arm == "mamba2-short" else 8)
    if arm in ("rwkv", "rwkv7", "mamba2", "mamba2-short", "xlstm"):
        result = text(cases, Path(fixtures), arm)
    else:
        result = {"ctm": ctm, "cfc": cfc}[arm](cases, Path(fixtures))
    print(json.dumps(result, sort_keys=True, allow_nan=False))


if __name__ == "__main__":
    main()
