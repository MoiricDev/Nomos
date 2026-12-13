"""Read the independent scores and apply the preregistered held-family gate."""

import collections
import itertools
import json
from pathlib import Path
import statistics
import sys

SEEDS = (11, 23, 47)
LEARNED = ("denoise_reverse", "denoise_confidence", "mask_reverse", "mask_confidence", "ar_block")
BASELINES = ("mask_confidence", "ar_block", "grammar")


def rows(path):
    return [json.loads(line) for line in Path(path).read_bytes().splitlines()]


def compare(score_path, prediction_path, timing_path):
    score = json.loads(Path(score_path).read_bytes())
    if score["schema"] != "violet/x18-edit-score/v1":
        raise ValueError("unreviewed score schema")
    counts = {tuple(row["key"]): row for row in score["counts"]}
    held = sorted({family for split, family, _, *_ in counts if split == "test" and family != "all"})
    if len(held) != 6:
        raise ValueError("held families missing")

    def view(family, stratum, arm, seed, passes):
        if arm == "grammar":
            seed, passes = 0, 0
        return counts["test", family, stratum, arm, seed, passes]

    def wins(family, arm, seed):
        return sum(view(family, stratum, arm, seed, 4)["exact_equivalent"]
                   for stratum in ("identified", "ambiguous"))

    by_arm = {}
    for arm in BASELINES:
        effect = {
            str(seed): sum(wins(f, "denoise_reverse", seed) - wins(f, arm, seed) for f in held) / 144
            for seed in SEEDS
        }
        differences = [sum(wins(f, "denoise_reverse", seed) - wins(f, arm, seed)
                           for seed in SEEDS) / (24 * len(SEEDS)) for f in held]
        distribution = sorted(sum(sample) / 6 for sample in itertools.product(differences, repeat=6))
        by_arm[arm] = {
            "seed_difference": effect,
            "paired_family_5th_percentile": distribution[int((len(distribution) - 1) * 0.05)],
        }
    passed = all(min(row["seed_difference"].values()) >= 0.05 and row["paired_family_5th_percentile"] > 0
                 for row in by_arm.values())
    projections = rows(prediction_path)
    keyed = {(r["id"], r["arm"], r["seed"], r["passes"]): r for r in projections}
    for r in projections:
        if r["passes"] == 1 and r["arm"].endswith("_reverse"):
            same = keyed[r["id"], r["arm"].replace("_reverse", "_confidence"), r["seed"], 1]
            if r["slots"] != same["slots"]:
                raise ValueError("one-call crossed schedule changed the patch")
    samples = collections.defaultdict(list)
    for r in rows(timing_path):
        row = keyed[r["id"], r["arm"], r["seed"], r["passes"]]
        if row["split"] == "test":
            samples[r["arm"], r["passes"]].append(r["elapsed_ns"])
    timing = [
        {"arm": arm, "passes": passes, "n": len(group),
         "median_ns": statistics.median(group),
         "p95_ns": sorted(group)[int(0.95 * (len(group) - 1))]}
        for (arm, passes), group in sorted(samples.items())
    ]
    summary = []
    for arm in (*LEARNED, "grammar"):
        for passes in ((0,) if arm == "grammar" else (1, 2, 4)):
            for seed in ((0,) if arm == "grammar" else SEEDS):
                row = {"arm": arm, "passes": passes, "seed": seed}
                for stratum in ("identified", "ambiguous"):
                    result = [view(f, stratum, arm, seed, passes) for f in held]
                    for metric in ("cases", "exact_equivalent", "public_equivalent"):
                        row[f"{stratum}_{metric}"] = sum(r[metric] for r in result)
                summary.append(row)
    return {
        "schema": "violet/x18-edit-decision/v1", "admitted": passed,
        "comparisons": by_arm, "held": summary, "timing": timing,
        "native_variants": score["native_variants"],
    }


if __name__ == "__main__":
    print(json.dumps(compare(*sys.argv[1:]), indent=2, sort_keys=True))
