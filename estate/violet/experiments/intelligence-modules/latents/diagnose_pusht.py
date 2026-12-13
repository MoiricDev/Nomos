"""Measure target clustering on frozen grader artifacts after primary PushT scoring."""
import argparse
import base64
from hashlib import sha256
from itertools import combinations
import json
from pathlib import Path
from statistics import mean

from score import mse, rows, value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target_images", type=Path)
    parser.add_argument("target_embeddings", type=Path)
    parser.add_argument("native_predictions", type=Path)
    args = parser.parse_args()
    images = rows(args.target_images)
    references = rows(args.target_embeddings)
    predictions = rows(args.native_predictions)
    if images.keys() != references.keys() or predictions.keys() != references.keys():
        raise ValueError("episode IDs differ")
    targets = [value(references[key], "latent_embedding") for key in images]
    forecasts = [value(predictions[key], "latent_embedding") for key in images]
    jpeg_digests = {sha256(base64.b64decode(row["case"]["image"], validate=True)).hexdigest()
                    for row in images.values()}
    pairwise = [mse(a, b) for a, b in combinations(targets, 2)]
    rotated = [mse(a, b) for a, b in zip(targets, [*targets[1:], targets[0]], strict=True)]
    leave_one_out = []
    for index, target in enumerate(targets):
        other_targets = targets[:index] + targets[index + 1:]
        centroid = [mean(coordinate) for coordinate in zip(*other_targets, strict=True)]
        leave_one_out.append(mse(target, centroid))
    rank = []
    native_own = []
    native_rotated = []
    random_hits = []
    random_rr = []
    for index, forecast in enumerate(forecasts):
        errors = [mse(forecast, target) for target in targets]
        own_error = errors[index]
        candidate_ranks = [1 + sum(other < error for other in errors) for error in errors]
        rank.append(candidate_ranks[index])
        random_hits.append(mean(item == 1 for item in candidate_ranks))
        random_rr.append(mean(1 / item for item in candidate_ranks))
        native_own.append(own_error)
        native_rotated.append(errors[(index + 1) % len(targets)])
    print(json.dumps({
        "scope": "post-hoc frozen-sample diagnostics using grader targets",
        "distinct_target_jpegs": len(jpeg_digests),
        "target_pairwise_mse": {"pairs": len(pairwise), "min": min(pairwise), "max": max(pairwise),
                                "mean": mean(pairwise)},
        "one_place_target_rotation": {"min": min(rotated), "max": max(rotated), "mean": mean(rotated)},
        "leave_one_out_target_centroid_mean_mse": mean(leave_one_out),
        "native_prediction_target_matching": {
            "rank_rule": "one plus the number of strictly closer encoded targets",
            "true_target_rank_one_count_including_ties": rank.count(1),
            "mean_reciprocal_rank": mean(1 / item for item in rank),
            "random_target_label_expected_rank_one_count": sum(random_hits),
            "random_target_label_expected_mean_reciprocal_rank": mean(random_rr),
            "prediction_to_own_target_mean_mse": mean(native_own),
            "prediction_to_next_episode_target_mean_mse": mean(native_rotated),
        },
    }, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
