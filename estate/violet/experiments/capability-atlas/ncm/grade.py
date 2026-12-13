#!/usr/bin/env python3
"""Grade frozen NCM predictions and assemble case-paired evidence."""

import argparse
import csv
import hashlib
import json
from pathlib import Path
import subprocess
import sys


ARMS = ("native", "first-head", "last-head", "decoder", "restored-decoder",
        "first-scale", "mid-scale", "penultimate-scale")
MODELS = ("xsum", "tinystories", "sudoku")
PRIMARY = {"xsum": "rougeL", "sudoku": "solved"}
WORKER_FIELDS = ("source_revision", "elapsed_seconds", "memory_peak_bytes", "command_cpu")


def read(path):
    return json.loads(path.read_text())


def read_predictions(path):
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    predictions = {row["id"]: row["prediction"] for row in rows}
    assert len(predictions) == len(rows)
    return predictions


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def assert_files(directory, manifest):
    for name, expected in manifest.items():
        assert sha256(directory / name) == expected, name


def score(source, directory, case_file, refs, output, model):
    def run(scorer, arguments):
        subprocess.run([sys.executable, "-B", str(source / scorer), "--inputs", str(case_file),
                        *arguments], check=True)

    if model == "xsum":
        predictions = []
        for arm in ARMS:
            predictions += ["--prediction", f"{arm}={directory / (arm + '.predictions.jsonl')}"]
        path = output / "xsum-rouge.json"
        run("score_xsum.py", ["--refs", str(refs / "xsum.jsonl"), "--output", str(path), *predictions])
        grades = read(path)["arms"]
        return {arm: {row["id"]: row for row in result["per_case"]} for arm, result in grades.items()}

    grades = {}
    for arm in ARMS:
        path = output / f"sudoku-{arm}.json"
        run("score_sudoku.py", ["--solutions", str(refs / "sudoku.pickle"),
                               "--predictions", str(directory / f"{arm}.predictions.jsonl"),
                               "--output", str(path)])
        grades[arm] = {row["id"]: row for row in read(path)["rows"]}
    return grades


def summarize(rows, level_widths, task, baseline):
    n = len(rows)
    total_code = sum(level_widths) * n
    raw = sum(row["raw_ids_changed"] for row in rows)
    raw_width = rows[0]["raw_width"]
    record = {
        "cases": n,
        "prediction_changes": sum(row["prediction_changed"] for row in rows),
        "empty_predictions": sum(row["rendered_characters"] == 0 for row in rows),
        "raw_positions_changed": raw,
        "raw_positions_total": raw_width * n,
        "cases_with_at_least_quarter_raw_drift": sum(4 * row["raw_ids_changed"] >= raw_width for row in rows),
        "code_positions_changed": sum(sum(row["changed_positions_by_level"]) for row in rows),
        "code_positions_total": total_code,
        "observable_token_count_range": [min(row["visible_token_count"] for row in rows),
                                         max(row["visible_token_count"] for row in rows)],
    }
    if task in PRIMARY:
        primary = PRIMARY[task]
        scores = [float(row["grade"][primary]) for row in rows]
        baseline_scores = [float(row[primary]) for row in baseline.values()]
        assert len(scores) == len(baseline_scores)
        deltas = [float(row["grade"][primary]) - float(baseline[row["id"]][primary]) for row in rows]
        wins = sum(delta > 1e-9 for delta in deltas)
        losses = sum(delta < -1e-9 for delta in deltas)
        record.update(primary=primary, mean=sum(scores) / n, mean_delta=sum(deltas) / n,
                      wins_ties_losses=[wins, n - wins - losses, losses])
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign", type=Path, help="Directory holding runs and projected panels")
    parser.add_argument("output", type=Path, help="Fresh grading directory inside campaign archive")
    parser.add_argument("--run-suffix", default="02")
    args = parser.parse_args()
    source = Path(__file__).resolve().parents[3] / "experiments/intelligence-modules/evaluation"
    panels = args.campaign / "panels"
    panel_manifest = read(panels / "inputs.json")
    assert_files(panels, panel_manifest["panel_sha256"])
    args.output.mkdir(mode=0o700)
    result = {"panels": panel_manifest, "models": {}}
    for model in MODELS:
        run_id = f"{model}-{args.run_suffix}"
        directory = args.campaign / run_id
        input_manifest = read(directory / "inputs.json")
        output_manifest_path = directory / "outputs.json"
        output_manifest = read(output_manifest_path)
        assert_files(directory, output_manifest)
        reference_case_file = panels / "cases" / f"{model}.jsonl"
        assert input_manifest["case_sha256"] == sha256(reference_case_file)
        receipt = read(args.campaign / f"{run_id}.worker.json")
        assert receipt["status"] == "passed"
        report = read(directory / "report.json")
        grades = (score(source, directory, reference_case_file, panels / "references", args.output, model)
                  if model in PRIMARY else {})
        native = read_predictions(directory / "native.predictions.jsonl")
        for name, arm in report["arms"].items():
            rows = arm["rows"]
            predictions = read_predictions(directory / f"{name}.predictions.jsonl")
            assert set(predictions) == set(native) == {row["id"] for row in rows}
            for row in rows:
                row["prediction_changed"] = predictions[row["id"]] != native[row["id"]]
            if grades:
                assert set(grades[name]) == {row["id"] for row in rows}
                for row in rows:
                    row["grade"] = grades[name][row["id"]]
            arm["summary"] = summarize(rows, report["scale_widths"], model, grades.get("native"))
        if model == "xsum":
            report["lead_rouge"] = list(grades["lead"].values())
        report["inputs"] = input_manifest
        report["worker"] = {key: receipt[key] for key in WORKER_FIELDS}
        report["predictions_sha256"] = {arm: output_manifest[f"{arm}.predictions.jsonl"] for arm in ARMS}
        report["archive_run"] = run_id
        report["archive_outputs_manifest_sha256"] = sha256(output_manifest_path)
        result["models"][model] = report
    with (args.output / "results.json").open("x", encoding="utf-8") as stream:
        json.dump(result, stream, indent=2, allow_nan=False)
        stream.write("\n")
    with (args.output / "per-case.tsv").open("x", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
        writer.writerow(("model", "arm", "case_id", "prediction_changed", "first_changed_scale",
                         "code_positions_changed_by_scale", "raw_ids_changed", "raw_width",
                         "first_changed_raw_id_position", "visible_token_count",
                         "rouge_l_f1", "sudoku_valid", "sudoku_clues", "sudoku_solved",
                         "sudoku_published_match"))
        for model, report in result["models"].items():
            for arm, value in report["arms"].items():
                for row in value["rows"]:
                    grade = row.get("grade", {})
                    fields = (model, arm, row["id"], int(row["prediction_changed"]),
                              row["first_changed_level"],
                              ",".join(map(str, row["changed_positions_by_level"])),
                              row["raw_ids_changed"], row["raw_width"],
                              row["first_raw_id_change"], row["visible_token_count"],
                              grade.get("rougeL"), grade.get("valid_grid"),
                              grade.get("clues_preserved"), grade.get("solved"),
                              grade.get("published_solution_match"))
                    writer.writerow("-" if value is None else value for value in fields)


if __name__ == "__main__":
    main()
