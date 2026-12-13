"""Admit the comparison and score committed predictions against simulator terminals."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import random
import statistics

MODES = ("native", "svg", "svg-style", "native-mirror", "svg-mirror")
ROSTERS = {"development": range(431000, 431016), "held": range(431100, 431132)}


def read(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def single(path):
    (record,) = read(path)
    return record


def values(row, key, length):
    xs = row[key]
    if len(xs) != length or any(not math.isfinite(x) for x in xs):
        raise ValueError(f"invalid {key} data")
    return xs


def indexed(rows, expected):
    output = {}
    for row in rows:
        key = row["id"]
        if key not in expected or key in output:
            raise ValueError(f"unexpected or repeated case: {key}")
        output[key] = row
    return output


def maximum(xs):
    return max(range(len(xs)), key=xs.__getitem__)


def minimum(xs):
    return min(range(len(xs)), key=xs.__getitem__)


def unique(xs):
    ranked = sorted(xs, reverse=True)
    return ranked[0] - ranked[1] > 1e-9


def percentile(xs, q):
    if not xs:
        return None
    return sorted(xs)[min(math.ceil(q * len(xs)) - 1, len(xs) - 1)]


def mean(xs):
    return statistics.mean(xs) if xs else None


def bootstrap(xs):
    if not xs:
        return None
    rng = random.Random(30540)
    sample = [sum(rng.choices(xs, k=len(xs))) / len(xs) for _ in range(10_000)]
    return [percentile(sample, 0.025), percentile(sample, 0.975)]


def admission(archive, roster, receipt):
    key_path = archive / "oracle.jsonl"
    if digest(key_path) != receipt["sha256"]["oracle.jsonl"]:
        raise ValueError("oracle changed after freeze")
    keys = read(key_path)
    seeds = list(ROSTERS[roster])
    if [key["seed"] for key in keys] != seeds:
        raise ValueError("sealed roster does not match the fixed seeds")
    ranges, movers, mirror_ranges, mirror_movers = [], [], [], []
    for row in keys:
        for field, buckets, move_counts in [
            ("original", ranges, movers), ("mirror", mirror_ranges, mirror_movers)
        ]:
            key = row[field]
            if len(key["branches"]) != 4:
                raise ValueError("illegal branch count")
            ious = [branch["iou"] for branch in key["branches"]]
            if not all(0.0 <= x <= 1.0 and math.isfinite(x) for x in ious):
                raise ValueError("invalid terminal overlap")
            buckets.append(max(ious) - min(ious))
            move_counts.append(sum(branch["contacts"] > 0 and branch["moved_pixels"] > 5.0
                                   for branch in key["branches"]))
    admitted = min(movers + mirror_movers) >= 2
    if roster == "held":
        admitted = admitted and statistics.median(ranges) > 0.05 and statistics.median(mirror_ranges) > 0.05
    return keys, {"admitted": admitted, "roster": roster,
                  "oracle_sha256": receipt["sha256"]["oracle.jsonl"],
                  "n_roots": len(keys), "moving_branches_min": min(movers),
                  "moving_mirror_branches_min": min(mirror_movers),
                  "median_iou_range": statistics.median(ranges),
                  "median_mirror_iou_range": statistics.median(mirror_ranges)}


def summarize(mode, keys, predictions, views):
    results = []
    for row in keys:
        identifier = f"{row['seed']}:{mode}"
        key = row["mirror"] if mode.endswith("mirror") else row["original"]
        ious = [branch["iou"] for branch in key["branches"]]
        cost = predictions.get(identifier)
        choice = minimum(values(cost, "costs", 4)) if cost is not None else None
        pixel = maximum(values(key["pixel_scores"], mode, 4))
        geometry = maximum(values(key, "geometry_scores", 4))
        results.append({"id": identifier, "choice": choice,
                        "iou": ious[choice] if choice is not None else None,
                        "pixel_choice": pixel, "pixel_iou": ious[pixel],
                        "geometry_iou": ious[geometry], "max_iou": max(ious),
                        "exact_choice": maximum(ious), "unique": unique(ious),
                        "initial_iou": key["initial_iou"],
                        "exact_seconds": key["exact_search_seconds"],
                        "model_seconds": cost["seconds"] if cost is not None else None,
                        "renderer_seconds": views[identifier]["renderer_seconds"],
                        "heuristic_seconds": views[identifier]["heuristic_seconds"],
                        "raster_iou_min": views[identifier]["raster_iou_min"]})
    available = [row for row in results if row["iou"] is not None]
    paired = [row["iou"] - row["pixel_iou"] for row in available]
    steady = results[1:] if mode == "native" else results
    warm = [row["model_seconds"] for row in steady if row["model_seconds"] is not None]
    summary = {"expected": len(results), "scored": len(available), "missing": len(results) - len(available),
               "model_iou_mean": mean([row["iou"] for row in available]),
               "same_information_pixel_iou_mean": mean([row["pixel_iou"] for row in results]),
               "privileged_geometry_iou_mean": mean([row["geometry_iou"] for row in results]),
               "exact_iou_mean": mean([row["max_iou"] for row in results]),
               "initial_iou_mean": mean([row["initial_iou"] for row in results]),
               "model_minus_pixel": mean(paired), "paired_95": bootstrap(paired),
               "model_exact_optimum": sum(abs(row["max_iou"] - row["iou"]) < 1e-9 for row in available),
               "pixel_exact_optimum": sum(abs(row["max_iou"] - row["pixel_iou"]) < 1e-9 for row in results),
               "exact_seconds_p95": percentile([row["exact_seconds"] for row in results], 0.95),
               "model_warm_seconds_p95": percentile(warm, 0.95),
               "model_first_seconds": results[0]["model_seconds"],
               "render_seconds_p95": percentile([row["renderer_seconds"] for row in results], 0.95),
               "pixel_heuristic_seconds_p95": percentile([row["heuristic_seconds"] for row in results], 0.95),
               "minimum_raster_iou": min(row["raster_iou_min"] for row in results)}
    return summary, results


def agreement(left, right, mirrored=False):
    eligible = [
        (a, b) for a, b in zip(left, right, strict=True) if a["unique"] and b["unique"]
        and (not mirrored or (a["exact_choice"] == b["exact_choice"]
                             and abs(a["max_iou"] - b["max_iou"]) <= 0.01))
    ]
    paired = [(a, b) for a, b in eligible if a["choice"] is not None and b["choice"] is not None]
    return {"unique_oracle_roots": len(eligible), "paired_roots": len(paired),
            "model_agreements": sum(a["choice"] == b["choice"] for a, b in paired),
            "pixel_agreements": sum(a["pixel_choice"] == b["pixel_choice"] for a, b in eligible)}


def grade(archive, inference, roster, receipt):
    expected = {f"{seed}:{mode}" for seed in ROSTERS[roster] for mode in MODES}
    terminal = json.loads((inference.parent / "terminal.json").read_text())
    prediction_path = inference / "predictions.jsonl"
    commit = single(inference / "prediction-seal.json")
    if commit["prediction_sha256"] != digest(prediction_path):
        raise ValueError("predictions changed after freeze")
    if commit["candidate_sha256"] != receipt["sha256"]["candidate.jsonl"]:
        raise ValueError("candidate input and prediction receipt disagree")
    predictions = indexed(read(prediction_path), expected)
    for row in predictions.values():
        if set(row) != {"id", "costs", "seconds"} or not 0 < row["seconds"] < math.inf:
            raise ValueError("invalid prediction output")
        values(row, "costs", 4)
    if receipt["sha256"]["views.jsonl"] != digest(archive / "views.jsonl"):
        raise ValueError("views changed after freeze")
    views = indexed(read(archive / "views.jsonl"), expected)
    if set(views) != expected:
        raise ValueError("renderer roster does not match")
    keys, checks = admission(archive, roster, receipt)
    summary, rows = {}, {}
    for mode in MODES:
        summary[mode], rows[mode] = summarize(mode, keys, predictions, views)
    invariance = {"svg_style": agreement(rows["svg"], rows["svg-style"]),
                  "svg_mirror": agreement(rows["svg"], rows["svg-mirror"], mirrored=True),
                  "native_mirror": agreement(rows["native"], rows["native-mirror"], mirrored=True)}
    rendered = [summary[mode] for mode in ("svg", "svg-style", "svg-mirror")]
    promotable = checks["admitted"] and len(predictions) == len(expected) and all(
        stats["model_minus_pixel"] >= 0.05 and stats["paired_95"][0] > 0 for stats in rendered)
    native = summary["native"]
    exact_preferred = (checks["admitted"] and len(predictions) == len(expected)
                       and native["exact_seconds_p95"] <= 1.0
                       and native["exact_iou_mean"] >= native["model_iou_mean"])
    return {"roster": roster, "expected": len(expected), "prediction_status": terminal["status"],
            "missing": sorted(expected - set(predictions)), "admission": checks, "modes": summary,
            "invariance": invariance, "held_promotion_gate": promotable if roster == "held" else None,
            "held_exact_preferred": exact_preferred if roster == "held" else None,
            "source_sha256": receipt["sha256"], "prediction_sha256": commit["prediction_sha256"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("roster", choices=tuple(ROSTERS))
    parser.add_argument("archive", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--predictions", type=Path)
    args = parser.parse_args()
    receipt = single(args.archive / "projections.jsonl")
    if receipt["roster"] != args.roster:
        raise ValueError("requested roster does not match frozen stage")
    if args.predictions is None:
        _, output = admission(args.archive, args.roster, receipt)
    else:
        output = grade(args.archive, args.predictions, args.roster, receipt)
    with args.destination.open("x") as stream:
        json.dump(output, stream, allow_nan=False, indent=2, sort_keys=True)
        stream.write("\n")
    return 0 if output.get("admitted", True) else 2


if __name__ == "__main__":
    raise SystemExit(main())
