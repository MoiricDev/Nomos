"""Validate frozen outputs and calculate paired structured-task results."""
from collections import Counter
import json
import math
from pathlib import Path
from statistics import median
import sys

HERE = Path(__file__).resolve().parent
PUZZLES = HERE.parents[1] / "intelligence-modules/puzzles"
sys.path.insert(0, str(PUZZLES))

from classical import shortest_path
from evidence import maze_valid, sudoku_valid
from maze_codec import ordered_path
from run import REGISTRY, sha, write_frozen
from trace import IDS

EFFECT = 0.0001
WEIGHT_ATLAS = REGISTRY / "module-survey-01/observations/weights/manifests"
LEGACY_PUZZLES = REGISTRY / "module-survey-01/puzzles"
CRAM_LEGACY = {"sudoku": "cram-sudoku-2-03", "graph": "cram-graph-2-03",
               "maze_unique": "cram-maze_unique-2-04"}


def load(path):
    return json.loads(path.read_text())


def rows(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def artifact(path, archive):
    return {"path": str(Path("capability-atlas-01/structured") / path.relative_to(archive)),
            "sha256": sha(path)}


def weight_atlas_link(module, receipt, *runtime_parameters):
    path = WEIGHT_ATLAS / f"{module.replace('/', '--')}.json"
    atlas = load(path)
    checkpoint_sha = receipt["artifact_sha256"]["/weights/checkpoint"]
    if not any(item["path"] == receipt["checkpoint_filename"] and item["sha256"] == checkpoint_sha
               for item in atlas["native_files"]):
        raise ValueError(f"{module} checkpoint differs from weight atlas")
    parameters = []
    for runtime in runtime_parameters:
        if runtime is None:
            parameters.append(None)
            continue
        matching = [tensor for tensor in atlas["tensors"]
                    if "/".join(tensor["locator"]) == runtime["stored_name"]]
        if len(matching) != 1:
            raise ValueError(f"{module} stored tensor locator not found: {runtime['stored_name']}")
        tensor = matching[0]
        if (runtime["sha256"] != tensor["sha256"] or runtime["shape"] != tensor["shape"]
                or runtime["dtype"].removeprefix("torch.") != tensor["dtype"]):
            raise ValueError(f"{module} stored tensor differs from weight atlas")
        parameters.append({**runtime, "storage_locator": tensor["locator"], "stored_name": tensor["name"]})
    return parameters, {"name": path.name, "sha256": sha(path)}


def graph_valid(board, proposal):
    colors = proposal.get("colors", [])
    return (proposal["kind"] == "coloring_solution"
            and len(colors) == board["node_count"]
            and all(0 <= color < board["color_count"] for color in colors)
            and all(colors[i] != colors[j] for i, j in board["edges"]))


def valid(task, board, proposal):
    if task == "sudoku":
        return sudoku_valid(board, proposal)
    if task == "graph":
        return graph_valid(board, proposal)
    if task.startswith("maze"):
        return maze_valid(board, proposal)
    return None


def legacy_cram_parity(task, cases, energies, checkpoint_sha):
    stem = LEGACY_PUZZLES / CRAM_LEGACY[task]
    path = stem.with_suffix(".run.json")
    receipt = load(path)
    diag = stem.with_suffix(".stderr")
    expected = LEGACY_PUZZLES / f"{task}.pairs.jsonl"
    if (receipt["candidate_exit"] or receipt["artifact_sha256"]["/weights/checkpoint"] != checkpoint_sha
            or receipt["cases_sha256"] != sha(expected) or receipt["stderr_sha256"] != sha(diag)
            or cases[:16] != rows(expected)):
        raise ValueError(f"legacy {task} fixture or checkpoint identity mismatch")
    previous = next(json.loads(line)["energies"] for line in diag.read_text().splitlines()
                    if line.startswith('{"engine"'))
    paired = list(zip(energies[:32], previous, strict=True))
    if not all(math.isclose(a, b, rel_tol=0.00001, abs_tol=0.001) for a, b in paired):
        raise ValueError(f"published X-26 {task} legacy baseline did not replay")
    return {"n": 16, "run_sha256": sha(path), "diagnostic_sha256": sha(diag),
            "max_abs_error": max(abs(a - b) for a, b in paired)}


def score_pair_arms(task, source, key_rows, prediction, checkpoint_sha):
    before = prediction["arms"]["baseline"]
    zero = prediction["arms"]["zero"]
    after = prediction["arms"]["restore"]
    half = prediction["arms"]["half"]
    original, removed, halfway = (arm["energies"] for arm in (before, zero, half))
    input_ok = []
    for row, key in zip(source, key_rows, strict=True):
        puzzle = row["case"]["puzzle"]
        options = row["case"]["options"]
        input_ok.append(options[key["choice"]] == key["good"] and options[1 - key["choice"]] == key["broken"]
                        and valid(task, puzzle, key["good"]) and not valid(task, puzzle, key["broken"]))
    if not all(input_ok):
        raise ValueError("independent constraints failed to distinguish a pair")
    restore_exact = before == after
    zero_error = max(abs(a - b) for a, b in zip(removed, prediction["independent_zero"], strict=True))
    midpoint_error = max(abs(h - (a + b) / 2) for a, b, h in zip(original, removed, halfway, strict=True))
    midpoint_ok = all(math.isclose(h, (a + b) / 2, abs_tol=0.001, rel_tol=0.00001)
                      for a, b, h in zip(original, removed, halfway, strict=True))
    zero_ok = all(math.isclose(z, b, abs_tol=0.001, rel_tol=0.00001)
                  for z, b in zip(removed, prediction["independent_zero"], strict=True))
    if not restore_exact or not midpoint_ok or not zero_ok:
        raise ValueError(f"energy acceptance violation: {restore_exact=}, {midpoint_ok=}, {zero_ok=}")
    records = []
    for index, key in enumerate(key_rows):
        item = {"id": key["id"]}
        for arm, trace in prediction["arms"].items():
            a, b = trace["energies"][2 * index:2 * index + 2]
            item[arm] = {"margin": (b - a) if key["choice"] == 0 else (a - b),
                         "correct": int(b < a) == key["choice"]}
        records.append(item)

    cohorts = {}
    for label, cohort in (("previous", records[:16]), ("fresh", records[16:])):
        arm_summary = {}
        for arm in prediction["arms"]:
            margins = [row[arm]["margin"] for row in cohort]
            deltas = [row[arm]["margin"] - row["baseline"]["margin"] for row in cohort]
            arm_summary[arm] = {
                "paired_choice_correct": sum(row[arm]["correct"] for row in cohort),
                "strict_good_order": sum(margin > 0 for margin in margins),
                "tie": margins.count(0),
                "median_margin": median(margins),
                "median_margin_delta_vs_baseline": median(deltas),
                "absolute_margin_delta_above_threshold": sum(abs(delta) > EFFECT for delta in deltas),
                "margin_increase_above_threshold": sum(delta > EFFECT for delta in deltas),
                "margin_decrease_above_threshold": sum(delta < -EFFECT for delta in deltas),
                "margins_by_case_order": margins,
            }
        cohorts[label] = {"n": len(cohort), "ids": [row["id"] for row in cohort], "arms": arm_summary}
    return {"cohorts": cohorts, "score_evaluations_per_arm": 2 * len(records),
            "legacy_baseline_replay": legacy_cram_parity(task, source, original, checkpoint_sha),
            "restore_bit_exact": restore_exact, "midpoint_max_abs_error": midpoint_error,
            "zero_reconstruction_max_abs_error": zero_error, "constraints_verified": sum(input_ok),
            "arm_weight_and_stage": {arm: {"weight": trace["weight"], "stage": trace["stage_tensor"]}
                                     for arm, trace in prediction["arms"].items()}}


def decoded(task, puzzle, tokens):
    if task == "sudoku" and all(2 <= token <= 10 for token in tokens):
        return {"kind": "sudoku_solution", "cells": "".join(str(token - 1) for token in tokens)}
    if task == "graph" and all(3 <= token <= 5 for token in tokens[:8]):
        return {"kind": "coloring_solution", "colors": [token - 3 for token in tokens[:8]]}
    if task == "pencil":
        return {"kind": "pencil_solution", "tokens": tokens}
    if task.startswith("maze"):
        start, end = puzzle["start"], puzzle["end"]
        marked = {i for i, token in enumerate(tokens) if token == 5} | {start, end}
        path = ordered_path(marked, start, end, puzzle["height"], puzzle["width"])
        if path is not None:
            return {"kind": "path_solution", "path": path}
    return {"kind": "abstain"}


def graded_tokens(task, board, good):
    if task == "graph":
        return tuple(enumerate(color + 3 for color in good["colors"]))
    if task == "sudoku":
        return [(i, int(good["cells"][i]) + 1) for i, cell in enumerate(board["cells"]) if cell == "0"]
    if task == "pencil":
        return [(i, answer) for i, answer in enumerate(good["tokens"]) if answer != board["tokens"][i]]
    start, end = board["start"], board["end"]
    path = set(good["path"])
    return [(i, 5 if i in path else 2) for i, wall in enumerate(board["walls"])
            if not wall and i not in {start, end}]


def structural_stats(key, source, keys, prediction, design):
    engine, task = key.split("/")
    arms = prediction["arms"]
    anchor = arms["baseline"]["rows"]
    original = arms["baseline"]["weight"]
    target_name = design["tensor"]
    if arms["zero"]["weight"]["l2"] != 0 or arms["restore"]["weight"] != original:
        raise ValueError("runtime weight zero or restore failed")
    replay = arms["restore"]["rows"]
    if len(replay) != 1 or replay[0]["first"] != anchor[0]["first"]:
        raise ValueError("restore first stage differed")
    for depth, point in replay[0]["depths"].items():
        if not all(item["max_abs"] == 0 for item in point["delta"].values()):
            raise ValueError("nonzero restore delta")
        if {key: item for key, item in point.items() if key != "delta"} != {
                key: item for key, item in anchor[0]["depths"][depth].items() if key != "delta"}:
            raise ValueError("restore point differed")
    if not all(valid(task, row["case"], key["good"]) for row, key in zip(source, keys, strict=True)
               if task != "pencil"):
        raise ValueError("public reference fails independent constraints")

    arm_summary = {}
    for arm, episode in arms.items():
        n = 1 if arm == "restore" else len(source)
        if len(episode["rows"]) != n:
            raise ValueError("arm denominator mismatch")
        by_depth = {str(step): [] for step in design["depths"]}
        first_stages = Counter()
        for idx, (row, base) in enumerate(zip(episode["rows"], anchor[:n], strict=True)):
            if set(row["depths"]) != set(by_depth):
                raise ValueError("missing preregistered depth")
            first = row["first"]
            baseline = base["first"]
            if engine == "ebr":
                invariant = ("differentiation_point", "puzzle_embedding", "head_input")
                for name in invariant:
                    first_stages[f"same_{name}"] += first[name] == baseline[name]
                first_stages["gradient_zero"] += first["gradient"]["l2"] == 0
                first_stages["energy_reconstruction_close"] += math.isclose(
                    first["native_energy"], first["direct_energy"], abs_tol=0.001, rel_tol=0.00001)
                first_stages["max_energy_reconstruction_abs_error"] = max(
                    first_stages["max_energy_reconstruction_abs_error"],
                    abs(first["native_energy"] - first["direct_energy"]))
            else:
                for name, stage in first.items():
                    prefix = "target" if name == target_name else "sham"
                    first_stages[f"{prefix}_same_first_input"] += stage["input"] == baseline[name]["input"]
                    first_stages[f"{prefix}_zero_first_output"] += stage["output"]["l2"] == 0

            board, good = source[idx]["case"], keys[idx]["good"]
            case_id = keys[idx]["id"]
            for depth, point in row["depths"].items():
                control = base["depths"][depth]
                tokens = point["argmax"]
                expected = graded_tokens(task, board, good)
                differences = sum(a != b for a, b in zip(tokens, control["argmax"], strict=True))
                output = decoded(task, board, tokens)
                is_valid = valid(task, board, output)
                bits = {name: point[name]["sha256"] == control[name]["sha256"]
                        for name in ("latent", "z_H", "z_L", "logits") if name in point}
                sample = {"id": case_id, "exact_reference": output == good,
                          "valid": is_valid, "abstained": output["kind"] == "abstain",
                          "correct_graded_tokens": sum(tokens[i] == token for i, token in expected),
                          "graded_tokens": len(expected), "changed_argmax_tokens": differences,
                          "bit_exact": bits, "delta": point["delta"],
                          "native_calls": point.get("projection_calls", point.get("gradient_calls"))}
                if task.startswith("maze"):
                    sample["shortest"] = is_valid and len(output["path"]) == len(shortest_path(board))
                by_depth[depth].append(sample)

        if engine == "ebr":
            if any(first_stages[f"same_{name}"] != n for name in invariant):
                raise ValueError("EBR first gradient call inputs were not held fixed")
            if first_stages["energy_reconstruction_close"] != n or (arm == "zero" and first_stages["gradient_zero"] != n):
                raise ValueError("EBR energy reconstruction or zero gradient failed")
        elif arm == "zero" and (first_stages["target_same_first_input"] != n
                                or first_stages["target_zero_first_output"] != n):
            raise ValueError("zeroed native projection failed the same-input local check")
        elif arm == "sham" and (first_stages["sham_same_first_input"] != n
                                or first_stages["sham_zero_first_output"] != n
                                or episode["sham_weight"]["l2"] != 0
                                or episode["weight"] != original):
            raise ValueError("HRM sham failed the matched isolated edit check")
        plain = {}
        for depth, samples in by_depth.items():
            d = {metric: sum(item[metric] for item in samples)
                 for metric in ("exact_reference", "abstained", "correct_graded_tokens", "graded_tokens")}
            if task != "pencil":
                d["valid"] = sum(item["valid"] for item in samples)
            if task.startswith("maze"):
                d["shortest"] = sum(item["shortest"] for item in samples)
            d["case_argmax_changed"] = sum(item["changed_argmax_tokens"] > 0 for item in samples)
            d["median_changed_argmax_tokens"] = median(item["changed_argmax_tokens"] for item in samples)
            d["native_calls_per_case"] = samples[0]["native_calls"]
            if any(row["native_calls"] != d["native_calls_per_case"] for row in samples):
                raise ValueError("unexpected difference in call budgets")
            d["rmse_over_threshold"] = {
                name: sum(item["delta"][name]["rmse"] > EFFECT for item in samples)
                for name in samples[0]["delta"]}
            d["median_rmse_vs_baseline"] = {
                name: median(item["delta"][name]["rmse"] for item in samples)
                for name in samples[0]["delta"]}
            d["exact_case_ids"] = [item["id"] for item in samples if item["exact_reference"]]
            if arm not in ("baseline", "restore"):
                d["logits_rmse_by_case_order"] = [item["delta"]["logits"]["rmse"] for item in samples]
            plain[depth] = d
        low, high = map(str, design["depths"])
        transitions = list(zip(by_depth[low], by_depth[high], strict=True))
        exact_deltas = [after["exact_reference"] - before["exact_reference"]
                        for before, after in transitions]
        arm_summary[arm] = {"n": n, "weight": episode["weight"], "first_stage_counts": dict(first_stages),
                            "depths": plain, "ids": [item["id"] for item in source[:n]],
                            "depth_exact_gains": exact_deltas.count(1), "depth_exact_losses": exact_deltas.count(-1),
                            "depth_exact_unchanged": exact_deltas.count(0)}
        if "sham_weight" in episode:
            arm_summary[arm]["sham_weight"] = episode["sham_weight"]
        if engine == "ebr":
            arm_summary[arm]["first_gradient_l2_by_case_id"] = {
                source[i]["id"]: item["first"]["gradient"]["l2"]
                for i, item in enumerate(episode["rows"])}
    result = {"arms": arm_summary, "restore_bit_exact": True}
    if task == "pencil":
        result["puzzle_types"] = dict(Counter(key["puzzle_type"] for key in keys))
    return result


CAPABILITIES = {
    ("cram", "sudoku"): "Does native Sudoku energy distinguish a solved board from a one-cell violation?",
    ("cram", "graph"): "Does native graph energy distinguish a valid coloring from an edge conflict?",
    ("cram", "maze_unique"): "Does native Maze-Unique energy distinguish the sourced path from a broken path?",
    ("ebr", "sudoku"): "How does scalar energy drive Sudoku latent descent?",
    ("ebr", "graph"): "How does scalar energy drive graph-coloring latent descent?",
    ("ebr", "maze_hard"): "How does scalar energy drive Maze-Hard latent descent?",
    ("trm", "sudoku"): "How does token mixing affect recursive Sudoku representations?",
    ("trm", "pencil"): "How does the attention projection affect recursive PPBench representations?",
    ("hrm", "maze_hard"): "How do high- and low-level attention projections affect recursive Maze-Hard representations?",
}


def claims_for(result):
    claims = []
    for key, row in result["checkpoints"].items():
        if "outcome" not in row:
            continue
        engine, task = key.split("/")
        arm = row["outcome"]
        tensors = [row["target"]["stored_name"]]
        if engine == "cram":
            fresh = arm["cohorts"]["fresh"]
            n = fresh["n"]
            base, zero = (fresh["arms"][name] for name in ("baseline", "zero"))
            obs = (f"Zeroing changed {zero['absolute_margin_delta_above_threshold']}/{n} fresh signed margins "
                   f"by more than {EFFECT:g}. Strict good ordering was {base['strict_good_order']}/{n} at baseline "
                   f"and {zero['strict_good_order']}/{n} after zeroing, with {zero['tie']} edited ties. "
                   f"Restore was bit-exact on all {2*n} old and fresh pairs.")
            limit = "Two supplied proposals per public board. No puzzle generation or search was measured."
        else:
            final = str(max(row["depths"]))
            zero = arm["arms"]["zero"]
            n = zero["n"]
            changed = zero["depths"][final]["rmse_over_threshold"]["logits"]
            if engine == "ebr":
                count = zero["first_stage_counts"]["gradient_zero"]
                obs = f"Zeroing the EMA projection zeroed the first native gradient on {count}/{n} fresh boards. "
                limit = "Single projection and fixed seed. The short CPU rollout and public board count limit task claims."
            else:
                count = zero["first_stage_counts"]["target_zero_first_output"]
                obs = f"Zeroing the projection zeroed the same-input first native output on {count}/{n} fresh boards. "
                limit = "CPU float32 public spot check. Local projection edits and depth changes measure different interventions."
            obs += (f"Depth {final} logits RMSE exceeded {EFFECT:g} on {changed}/{n} boards. "
                    f"The first-board restore was bit-exact.")
            if row.get("sham"):
                tensors.append(row["sham"]["stored_name"])
                sham = arm["arms"]["sham"]["depths"][final]
                obs += (f" The same-shape low-level zero edit changed depth-{final} argmax tokens "
                        f"on {sham['case_argmax_changed']}/{n} boards.")
                limit += " The stage control matches edit operation and tensor shape."
        claims.append({"module": row["module"], "capability": CAPABILITIES[engine, task],
                       "site": row["stage"], "tensors": tensors, "evidence_kind": "weight_intervention",
                       "observation": obs, "limitation": limit,
                       "result": "experiments/capability-atlas/structured/result.json",
                       "checkpoint_id": row["module"]})
    return claims


def analyze(archive, names, output):
    design = load(HERE / "design.json")
    lock = load(HERE / "fixture-lock.json")
    fixture = archive / "fixture-01"
    if sha(fixture / "fixture.json") != lock["fixture_sha256"]:
        raise ValueError("fixture manifest differs from frozen revision")
    manifest = load(fixture / "fixture.json")
    records = {}
    failed = []
    for name in names:
        stem = archive / name
        receipt_path = stem.with_suffix(".run.json")
        worker_path = stem.with_suffix(".worker.json")
        worker = load(worker_path)
        attempt = {"worker": artifact(worker_path, archive), "worker_status": worker["status"],
                   "worker_seconds": worker.get("elapsed_seconds"), "worker_memory_peak_bytes": worker.get("memory_peak_bytes")}
        if not receipt_path.is_file():
            failed.append(attempt)
            continue
        receipt = load(receipt_path)
        attempt["command_receipt"] = artifact(receipt_path, archive)
        if receipt["candidate_exit"] or worker["status"] != "passed":
            attempt["candidate_exit"] = receipt["candidate_exit"]
            attempt["stderr"] = artifact(stem.with_suffix(".stderr"), archive)
            failed.append(attempt)
            continue
        key = receipt["key"]
        engine, task = key.split("/")
        if key in records or worker["source_revision"] != receipt["source_revision"]:
            raise ValueError("duplicate completed result or worker source mismatch")
        if (receipt["fixture_sha256"] != lock["fixture_sha256"]
                or receipt["protocol_sha256"] != sha(HERE / "protocol.md")
                or receipt["runner_sha256"] != sha(HERE / "launch.py")
                or any(receipt["artifact_sha256"][f"/adapter/{name}"] != sha(HERE / name)
                       for name in ("candidate.py", "design.json"))):
            raise ValueError("candidate source, protocol or fixture provenance mismatch")
        inputs = fixture / receipt["input_name"]
        refs = fixture / (f"{task}.cram.keys.jsonl" if engine == "cram" else f"{task}.keys.jsonl")
        candidate_output = stem.with_suffix(".json")
        if sha(candidate_output) != receipt["output_sha256"] or sha(inputs) != receipt["cases_sha256"]:
            raise ValueError("frozen output or input hash mismatch")
        if sha(refs) != lock["inputs_and_keys_sha256"][refs.name]:
            raise ValueError("reference key hash mismatch")
        prediction = load(candidate_output)
        cases, keys = rows(inputs), rows(refs)
        if not receipt["ids"] == prediction["ids"] == [row["id"] for row in cases] == [row["id"] for row in keys]:
            raise ValueError("mismatched ID joins")
        if prediction["target"]["runtime_name"] != design[key]["tensor"]:
            raise ValueError("target tensor differed from preregistration")
        if engine == "cram":
            outcome = score_pair_arms(task, cases, keys, prediction, receipt["artifact_sha256"]["/weights/checkpoint"])
        else:
            outcome = structural_stats(key, cases, keys, prediction, design[key])
        module = IDS[engine, task]
        (target, sham), weight_atlas = weight_atlas_link(module, receipt, prediction["target"], prediction.get("sham"))
        records[key] = {**attempt, "module": module, "stage": design[key]["stage"],
                        "depths": design[key]["depths"], "n": design[key]["n"],
                        "checkpoint_filename": receipt["checkpoint_filename"],
                        "checkpoint_revision": receipt["checkpoint_revision"],
                        "checkpoint_sha256": receipt["artifact_sha256"]["/weights/checkpoint"],
                        "implementation_repo": receipt["implementation_repo"],
                        "implementation_revision": receipt["implementation_revision"],
                        "native_adapter_sha256": receipt["artifact_sha256"]["/adapter/native.py"],
                        "torch_version": prediction["torch_version"],
                        "candidate_source_revision": receipt["source_revision"],
                        "candidate_seconds": prediction["elapsed_seconds"],
                        "inputs": artifact(inputs, archive), "keys": artifact(refs, archive),
                        "frozen_output": artifact(candidate_output, archive),
                        "target": target, "sham": sham, "weight_atlas": weight_atlas,
                        "ema_tensors_applied": prediction.get("ema_tensors_applied"),
                        "cell_activation": prediction.get("cell_activation"), "outcome": outcome}
    staging_attempts = [
        {"worker": artifact(path, archive), "worker_status": load(path)["status"]}
        for path in sorted(archive.glob("stage-*.worker.json"))
    ]
    result = {"effect_threshold": EFFECT, "fixture": artifact(fixture / "fixture.json", archive),
              "fixture_staging_attempts": staging_attempts,
              "source_corpora": manifest["sources"], "pencil_prior_corpus": manifest["pencil"]["previous_selection"],
              "checkpoints": records, "failed_attempts": failed, "missing": sorted(set(design) - set(records)),
              "analysis_source_sha256": sha(Path(__file__))}
    output.mkdir(mode=0o700)
    for name, result_data in (("result.json", result), ("claims.json", claims_for(result))):
        write_frozen(output / name, (json.dumps(result_data, indent=2, allow_nan=False) + "\n").encode())


if __name__ == "__main__":
    analyze(Path(sys.argv[1]), sys.argv[3:], Path(sys.argv[2]))
