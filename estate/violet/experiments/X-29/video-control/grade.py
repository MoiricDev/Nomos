"""Measure two frozen class predictions per validation clip."""

from argparse import ArgumentParser
from collections import Counter
from hashlib import sha256
import json
from math import isfinite
from pathlib import Path
from statistics import median


ARMS = {"video", "frame_7_repeated"}
DIRECTION = (43, 45)
ORDER = {
    "ordered": list(range(16)),
    "reversed": list(range(15, -1, -1)),
    "interior_scrambled": [0, *range(14, 0, -1), 15],
}


def direction_metrics(keys, predictions):
    by_pair = {(row["id"], row["mode"]): row for row in predictions}
    if len(keys) not in (8, 10, 12) or Counter(keys.values()) != {label: len(keys)//2 for label in DIRECTION}:
        raise ValueError("expected a balanced eight-, ten- or twelve-source direction cohort")
    if len(by_pair) != len(predictions) or set(by_pair) != {(case, mode) for case in keys for mode in ORDER}:
        raise ValueError("incomplete or duplicate motion predictions")
    arms = {mode: Counter(clips=len(keys), top1_reference=0, top5_reference=0, pair_reference=0, ties=0)
            for mode in ORDER}
    by_label = {label: Counter(clips=len(keys)//2, ordered_pair=0, reversed_inverse_pair=0, paired_both=0)
                for label in DIRECTION}
    causal = Counter(ordered_and_reversed_pair_correct=0, ordered_preference_lost_under_interior_reversal=0,
                     ordered_preference_gained_under_interior_reversal=0,
                     ordered_margin_larger_than_reversed=0, ordered_margin_larger_than_interior_reversal=0)
    same = Counter(reversed_features_same=0, interior_reversal_features_same=0)
    wall = {mode: [] for mode in ORDER}
    margins = []
    for case, label in keys.items():
        reference = DIRECTION[1 - DIRECTION.index(label)]
        samples = {}
        features = {}
        for mode, indices in ORDER.items():
            row = by_pair[case, mode]
            if row["frame_indices"] != indices or row["source_rgb_sha256"] != by_pair[case, "ordered"]["source_rgb_sha256"]:
                raise ValueError("conditions do not bind the intended order of identical source frames")
            logits = row["direction_logits"]
            if len(logits) != 2 or any(type(item) not in (int, float) or not isfinite(item) for item in logits):
                raise ValueError("invalid finite logits for the two direction labels")
            top = row["predicted"]
            if len(top) != 5 or len(set(top)) != 5 or any(type(i) is not int or not 0 <= i < 174 for i in top):
                raise ValueError("invalid full-head top-five list")
            margin = logits[DIRECTION.index(label)] - logits[1 - DIRECTION.index(label)]
            goal = reference if mode == "reversed" else label
            aligned = -margin if mode == "reversed" else margin
            arms[mode].update(top1_reference=int(top[0] == goal), top5_reference=int(goal in top),
                              pair_reference=int(aligned > 0), ties=int(aligned == 0))
            wall[mode].append(row["elapsed_ns"] / 1e9)
            samples[mode] = margin
            features[mode] = row["feature_sha256"]
        original, backward, interior = (samples[mode] for mode in ORDER)
        paired = original > 0 and backward < 0
        by_label[label].update(ordered_pair=int(original > 0), reversed_inverse_pair=int(backward < 0),
                               paired_both=int(paired))
        causal.update(ordered_and_reversed_pair_correct=int(paired),
                      ordered_preference_lost_under_interior_reversal=int(original > 0 >= interior),
                      ordered_preference_gained_under_interior_reversal=int(interior > 0 >= original),
                      ordered_margin_larger_than_reversed=int(original > backward),
                      ordered_margin_larger_than_interior_reversal=int(original > interior))
        same.update(reversed_features_same=int(features["ordered"] == features["reversed"]),
                    interior_reversal_features_same=int(features["ordered"] == features["interior_scrambled"]))
        margins.append((original - backward, original - interior))
    admitted_direction_role = (4 * causal["ordered_and_reversed_pair_correct"] >= 3 * len(keys)
                               and all(2 * counts["paired_both"] > counts["clips"] for counts in by_label.values()))
    interior_order_screen = (causal["ordered_preference_lost_under_interior_reversal"] >= 3
                             and causal["ordered_preference_gained_under_interior_reversal"] <= 1)
    return {
        "schema": "violet-ssv2-motion-order-score-v1",
        "enrolled": len(keys), "reference_kind": {"ordered": "official_native_label",
            "reversed": "synthetic_inverse_label", "interior_scrambled": "original_label_retention"},
        "counts": arms, "paired_by_official_label": by_label, "paired_effects": causal,
        "unchanged_encoder_features": same, "direction_role_screen": admitted_direction_role,
        "interior_order_screen": interior_order_screen,
        "median_original_label_margin_difference": {
            "ordered_minus_reversed": median(row[0] for row in margins),
            "ordered_minus_interior_reversal": median(row[1] for row in margins)},
        "worker_decision_wall_s_by_arm": {mode: [min(s), median(s), max(s)] for mode, s in wall.items()},
        "peak_rss_kib": max(row["peak_rss_kib"] for row in predictions),
    }


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("predictions", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--motion-projection", type=Path)
    parser.add_argument("--projection-sha256")
    parser.add_argument("--prediction-sha256")
    args = parser.parse_args()
    keys_raw = args.inputs.read_bytes()
    predictions_raw = args.predictions.read_bytes()
    keys = {row["id"]: row["label"] for row in json.loads(keys_raw)}
    rows = [json.loads(line) for line in predictions_raw.splitlines()]
    if args.motion_projection is not None:
        commitment = args.motion_projection.read_bytes()
        if (sha256(commitment).hexdigest() != args.projection_sha256
                or sha256(keys_raw).hexdigest() != json.loads(commitment)["key_sha256"]
                or sha256(predictions_raw).hexdigest() != args.prediction_sha256
                or len(keys) != len(json.loads(keys_raw))):
            raise ValueError("motion score inputs differ from the frozen commitments")
        summary = direction_metrics(keys, rows)
        summary.update(keys_sha256=sha256(keys_raw).hexdigest(),
                       predictions_sha256=args.prediction_sha256, projection_sha256=args.projection_sha256)
        with args.output.open("x") as stream:
            json.dump(summary, stream, sort_keys=True, indent=2, allow_nan=False)
            stream.write("\n")
        return
    if args.projection_sha256 is not None or args.prediction_sha256 is not None:
        parser.error("motion receipt hashes require --motion-projection")
    expected = {(key, arm) for key in keys for arm in ARMS}
    by_pair = {(row["id"], row["mode"]): row for row in rows}
    if len(keys) != 4 or expected != by_pair.keys() or len(by_pair) != len(rows):
        raise ValueError("four clips with two paired predictions are required")
    counts = {arm: Counter(clips=len(keys), top1=0, top5=0) for arm in ARMS}
    time = {arm: [] for arm in ARMS}
    for (key, arm), row in by_pair.items():
        predicted = row["predicted"]
        counts[arm]["top1"] += predicted[0] == keys[key]
        counts[arm]["top5"] += keys[key] in predicted
        time[arm].append(row["elapsed_ns"] / 1e9)
    summary = {
        "counts": counts,
        "worker_decision_wall_s_by_arm": {arm: [min(s), median(s), max(s)] for arm, s in time.items()},
        "peak_rss_kib": max(row["peak_rss_kib"] for row in rows),
        "different_encoder_feature_pairs": sum(by_pair[key, "video"]["feature_sha256"] !=
                                                 by_pair[key, "frame_7_repeated"]["feature_sha256"] for key in keys),
        "different_top1_prediction_pairs": sum(by_pair[key, "video"]["predicted"][0] !=
                                               by_pair[key, "frame_7_repeated"]["predicted"][0] for key in keys),
        "keys_sha256": sha256(keys_raw).hexdigest(),
        "predictions_sha256": sha256(predictions_raw).hexdigest(),
    }
    with args.output.open("x") as outfile:
        json.dump(summary, outfile, sort_keys=True, indent=2)
        outfile.write("\n")


if __name__ == "__main__":
    main()
