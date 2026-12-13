"""Evaluate the frozen X-20 held-depth admission rule."""

import itertools
import json
from pathlib import Path
import sys

SEEDS = (11, 23, 47)
CONTROLS = ("q2", "q4", "q6", "q8")


def admission(raw):
    score = json.loads(raw)
    if score["schema"] != "violet/x20-feedback-score/v1":
        raise ValueError("unexpected custody grade")
    families = {tuple(row["key"]): row for row in score["per_family"]}
    long = sorted({key[1] for key in families if key[0] == "test" and key[2] == 5})
    if len(long) != 3:
        raise ValueError("expected three long-route topology strata")

    def count(family, arm, seed, steps):
        row = families["test", family, 5, arm, seed, steps]
        if row["pairs"] != 32:
            raise ValueError("changed family coverage")
        return row["both_joint_correct"]

    def total(arm, seed, steps=5):
        return sum(count(family, arm, seed, steps) for family in long)

    exact = [total("exact", 0, k) for k in (1, 3, 5)]
    if exact != [0, 0, 96]:
        raise ValueError("the integer-equivalent reference failed the long-route control")
    rates = {}
    for arm in ("float", *CONTROLS, "float_reset", *(f"trace_{a}" for a in ("float", *CONTROLS))):
        rates[arm] = {str(seed): total(arm, seed) for seed in SEEDS}
    comparison = {}
    for baseline in CONTROLS:
        deltas = {
            str(seed): (total("float", seed) - total(baseline, seed)) / 96
            for seed in SEEDS
        }
        family_delta = {
            family: sum(count(family, "float", seed, 5) - count(family, baseline, seed, 5)
                        for seed in SEEDS) / (32 * len(SEEDS))
            for family in long
        }
        law = sorted(sum(family_delta[f] for f in sample) / len(long)
                     for sample in itertools.product(long, repeat=len(long)))
        comparison[baseline] = {"paired_deltas": deltas, "family_resample_5th_percentile": law[1]}
    gate = all(
        row["family_resample_5th_percentile"] > 0
        and min(row["paired_deltas"].values()) >= 0.05
        for row in comparison.values()
    ) and all(total("float", seed) > total("float_reset", seed) for seed in SEEDS)
    return {
        "schema": "violet/x20-feedback-decision/v1",
        "held_long_pairs": 96,
        "families": long,
        "rates": rates,
        "integer_equivalent_pairs_at_1_3_5": exact,
        "comparisons": comparison,
        "admitted": gate,
    }


if __name__ == "__main__":
    print(json.dumps(admission(Path(sys.argv[1]).read_bytes()), sort_keys=True, indent=2))
