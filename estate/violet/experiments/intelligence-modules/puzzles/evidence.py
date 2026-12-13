"""Build the compact X-26 result from frozen private receipts and outputs."""
import argparse
from collections import Counter
import json
from pathlib import Path

from classical import shortest_path
from run import sha
from trace import IDS

ROOT = "module-survey-01"
PAIRS = {"cram", "ebr"}


def load(path):
    return json.loads(path.read_text())


def by_id(path, field=None):
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    result = {row["id"]: row if field is None else row[field] for row in rows}
    if len(result) != len(rows):
        raise ValueError(f"duplicate IDs in {path.name}")
    return result


def sudoku_valid(case, prediction):
    result = prediction.get("cells", "")
    if prediction.get("kind") != "sudoku_solution" or len(result) != 81:
        return False
    want = set("123456789")
    if any(a != "0" and a != b for a, b in zip(case["cells"], result)):
        return False
    for i in range(9):
        if set(result[i * 9:i * 9 + 9]) != want or set(result[i::9]) != want:
            return False
        y, x = (i // 3) * 3, (i % 3) * 3
        box = {result[row * 9 + col] for row in range(y, y + 3) for col in range(x, x + 3)}
        if box != want:
            return False
    return True


def maze_valid(case, prediction):
    path = prediction.get("path", [])
    if prediction.get("kind") != "path_solution" or not path:
        return False
    width = case["width"]
    return (path[0] == case["start"] and path[-1] == case["end"] and len(path) == len(set(path))
            and all(type(i) is int and 0 <= i < len(case["walls"]) and not case["walls"][i] for i in path)
            and all(abs(a // width - b // width) + abs(a % width - b % width) == 1
                    for a, b in zip(path, path[1:])))


def score(puzzles, task, prediction, *, pair=False):
    cases = by_id(puzzles / f"{task}.cases.jsonl", "case")
    keys = by_id(puzzles / f"{task}.keys.jsonl")
    rows = by_id(prediction, "prediction")
    if set(rows) != set(cases) or set(rows) != set(keys):
        raise ValueError(f"{prediction.name}: different case, prediction, or key IDs")
    if pair:
        correct = sum(pred == {"kind": "energy_pair", "choice": keys[i]["choice"]} for i, pred in rows.items())
        return {"correct": correct, "incorrect": len(rows) - correct, "total": len(rows)}
    exact = sum(pred == keys[i]["good"] for i, pred in rows.items())
    abstained = sum(pred["kind"] == "abstain" for pred in rows.values())
    result = {"exact_reference": exact, "abstained": abstained, "total": len(rows)}
    if task == "sudoku":
        result["valid"] = sum(sudoku_valid(cases[i], row) for i, row in rows.items())
    elif task.startswith("maze"):
        valid = {i: row for i, row in rows.items() if maze_valid(cases[i], row)}
        result["valid"] = len(valid)
        result["shortest"] = sum(len(row["path"]) == len(shortest_path(cases[i])) for i, row in valid.items())
    return result


def artifact(path, root):
    return {"path": str(Path(ROOT) / path.relative_to(root)), "sha256": sha(path)}


def native_rows(root):
    puzzles = root / "puzzles"
    attempts, arms = [], {}
    for receipt in sorted(puzzles.glob("*.run.json")):
        record = load(receipt)
        engine, task, depth = record["engine"], record["task"], record["depth"]
        stem = receipt.name.removesuffix(".run.json")
        worker_path = puzzles / (stem + ".worker.json")
        worker = load(worker_path)
        outcome = {
            "checkpoint_id": IDS[engine, task], "task": task, "depth": depth, "n": record["case_count"],
            "candidate_exit": record["candidate_exit"], "elapsed_seconds": worker.get("elapsed_seconds"),
            "checkpoint_sha256": record["artifact_sha256"]["/weights/checkpoint"],
            "checkpoint_revision": record["checkpoint_revision"],
            "implementation_revision": record["implementation_revision"],
            "frozen_source_revision": record["source_revision"],
            "attempt_receipt": artifact(receipt, root), "worker_receipt": artifact(worker_path, root),
        }
        pair = engine in PAIRS
        cases = puzzles / f"{task}.{'pairs' if pair else 'cases'}.jsonl"
        detail_path = puzzles / (stem + ".stderr")
        outcome["input"] = artifact(cases, root)
        outcome["stderr"] = artifact(detail_path, root)
        if record["candidate_exit"] != 0:
            outcome["error"] = detail_path.read_text(errors="replace").strip().splitlines()[-1:]
            attempts.append(outcome)
            continue
        pred = puzzles / (stem + ".jsonl")
        if sha(pred) != record["predictions_sha256"] or sha(cases) != record["cases_sha256"]:
            raise ValueError(f"{stem}: input or frozen prediction hash mismatch")
        outcome["prediction"] = artifact(pred, root)
        outcome["score"] = score(puzzles, task, pred, pair=pair)
        for line in detail_path.read_text().splitlines():
            if not line.startswith('{"engine"'):
                continue
            diag = json.loads(line)
            outcome["native_evaluations"] = diag["evaluations"]
            outcome["adapter_elapsed_seconds"] = diag["elapsed_seconds"]
            if "recursive_compute_dtype" in diag:
                outcome["compute_dtype"] = diag["recursive_compute_dtype"]
            if pair:
                outcome["energy_ties"] = sum(a == b for a, b in zip(diag["energies"][::2], diag["energies"][1::2]))
        key = (engine, task, depth)
        if key in arms:
            raise ValueError(f"multiple passed attempts for {key}")
        arms[key] = outcome
    for worker_path in sorted(puzzles.glob("*.worker.json")):
        stem = worker_path.name.removesuffix(".worker.json")
        if (puzzles / f"{stem}.run.json").exists():
            continue
        worker = load(worker_path)
        if "experiments/intelligence-modules/puzzles/run.py" not in worker.get("command", []):
            continue
        if worker["status"] not in {"passed", "running", "starting"}:
            attempts.append({"worker_status": worker["status"], "command": worker["command"],
                             "elapsed_seconds": worker.get("elapsed_seconds"),
                             "worker_receipt": artifact(worker_path, root)})
    return list(arms.values()), attempts


def controls(root):
    puzzles = root / "puzzles"
    result = {}
    for task in ("sudoku", "maze_hard", "maze_unique"):
        prediction = puzzles / f"{task}-exact-01.jsonl"
        if prediction.exists():
            result[task] = {"score": score(puzzles, task, prediction), "prediction": artifact(prediction, root),
                            "receipt": artifact(prediction.with_suffix(".control.json"), root)}
    worker = puzzles / "exact-controls-01.worker.json"
    if worker.exists():
        result["worker"] = artifact(worker, root)
        result["sudoku_solver_source"] = artifact(puzzles / "sudoku-control-source.rs", root)
    pencil = puzzles / "ppbench-controls-01.json"
    if pencil.exists() and pencil.stat().st_size:
        result["pencil"] = {"score": load(pencil), "receipt": artifact(pencil, root),
                            "worker": artifact(puzzles / "ppbench-controls-01.worker.json", root)}
    return result


def traces(root):
    directory = root / "observations/runtime/puzzles-01"
    result = {}
    for path in sorted(directory.glob("*.json")):
        if path.name.endswith(".worker.json"):
            continue
        data = load(path)
        result[data["checkpoint_id"]] = {
            "trace": artifact(path, root), "worker": artifact(path.with_suffix(".worker.json"), root),
            "observed_stages": Counter(event["stage"] for event in data["stages"]),
            "parameter_tensors": len(data["parameters"]), "case_id": data["case_id"],
        }
    return result


def auxiliary_replays(root):
    independent = root / "verification"
    verified = {}
    for stem in ("cram", "cram-maze", "ebr", "exact", "native-puzzles", "hrm-1", "hrm-4"):
        records = [independent / (stem + suffix) for suffix in (".txt", ".worker.json")]
        if all(path.is_file() and path.stat().st_size for path in records) and load(records[1])["status"] == "passed":
            verified[stem] = [artifact(path, root) for path in records]
    reverse = root / "puzzles/recheck/maze-reverse.audit.json"
    if reverse.exists():
        verified["ebr_maze_option_order"] = {
            "audit": artifact(reverse, root), "outcome": load(reverse),
            "worker": artifact(reverse.with_name("maze-reverse.worker.json"), root),
        }
    trace_dir = root / "observations/runtime/puzzles-01"
    for worker in sorted(trace_dir.glob("*.worker.json")):
        if load(worker)["status"] == "failed":
            verified.setdefault("failed_calculation_trace_attempts", []).append({
                "worker": artifact(worker, root),
                "stderr": artifact(worker.with_name(worker.name.removesuffix(".worker.json") + ".stderr"), root),
            })
    return verified


def main(root, output):
    puzzles = root / "puzzles"
    stage = {}
    for task in ("sudoku", "graph", "maze_hard", "maze_unique", "pencil"):
        sets = [kind for kind in ("cases", "pairs", "keys") if (puzzles / f"{task}.{kind}.jsonl").exists()]
        stage[task] = {kind: artifact(puzzles / f"{task}.{kind}.jsonl", root) for kind in sets}
    stage["source_selection"] = artifact(puzzles / "selection.json", root)
    stage["source_worker"] = artifact(puzzles / "select-01.worker.json", root)
    if (puzzles / "pencil-selection.json").exists():
        stage["pencil_selection"] = artifact(puzzles / "pencil-selection.json", root)
        stage["pencil_builder_worker"] = artifact(puzzles / "ppbench-build-01.worker.json", root)
    arms, attempts = native_rows(root)
    trace_results = traces(root)
    report = {
        "scope": "Public native puzzle feasibility, with up to sixteen source-order examples per workload.",
        "pair_score": "Correct proposal choice from two supplied options. Index 0 breaks exact energy ties.",
        "recursive_score": "Clue-only output at one or four fixed ACT steps. Maze shortest-path and Sudoku legality supplement exact reference matching.",
        "staging": stage, "native_arms": arms, "failed_native_attempts": attempts,
        "exact_controls": controls(root), "calculation_traces": trace_results,
        "auxiliary_replays": auxiliary_replays(root),
        "checkpoints_with_native_predictions": sorted({row["checkpoint_id"] for row in arms}),
        "checkpoints_without_native_predictions": sorted(set(IDS.values()) - {row["checkpoint_id"] for row in arms}),
        "checkpoints_without_traces": sorted(set(IDS.values()) - set(trace_results)),
    }
    with output.open("x") as stream:
        print(json.dumps(report, indent=2), file=stream)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    main(args.root, args.output)
