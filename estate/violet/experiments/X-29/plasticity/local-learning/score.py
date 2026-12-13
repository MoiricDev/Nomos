"""Read frozen logits with an independent standard-library objective and label check."""

import argparse
import base64
import hashlib
import json
import math
from pathlib import Path
import struct

CANDIDATE = "e245635c4c463a42f5bc834e64a780a859669fd1"


def read(path):
    return json.loads(path.read_bytes())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def readout(encoded, dimensions):
    raw = base64.b64decode(encoded, validate=True)
    assert len(raw) == 4 * math.prod(dimensions)
    width = dimensions[-1]
    vectors = list(struct.iter_unpack(f"<{width}f", raw))
    assert all(math.isfinite(number) for row in vectors for number in row)
    return vectors


def eqprop(predictions, labels):
    assert len(labels) == 8
    results = {}
    for name in ("initial", "centered", "backprop"):
        arm = predictions["arms"][name]
        assert arm["updates"] == (0 if name == "initial" else 128)
        matrix = readout(arm["held_out"], (8, 10))
        selected = [max(range(10), key=row.__getitem__) for row in matrix]
        losses = [.5 * math.fsum((value - (col == target)) ** 2 for col, value in enumerate(row))
                  for row, target in zip(matrix, labels)]
        results[name] = {
            "correct": sum(got == expected for got, expected in zip(selected, labels)),
            "prediction": selected,
            "mean_half_squared_error": math.fsum(losses) / 8,
            "by_image_half_squared_error": losses,
            "fit_seconds": arm.get("fit_seconds"),
            "updates": arm["updates"],
            "parameters_sha256": arm["parameters_sha256"],
            "final_batch_loss": arm.get("final_batch_loss"),
        }
    assert predictions["initial_parameters_sha256"] == results["initial"]["parameters_sha256"]
    return {"cases": 8, "arms": results,
            "centered_fit_supported": results["centered"]["mean_half_squared_error"] <
            results["initial"]["mean_half_squared_error"]}


def bdh(predictions, labels, data):
    assert len(labels) == 8 and all(len(row) == 64 for row in labels)
    assert predictions["causal_source_perturbation_max_abs_error"] == 0.0
    starts = predictions["starts"]
    training = base64.b64decode(data["train"], validate=True)
    testing = base64.b64decode(data["test"], validate=True)
    assert len(starts) == 80 and all(len(row) == 4 for row in starts)
    counts = [[1 / 256] * 256 for _ in range(256)]
    for batch in starts:
        for start in batch:
            assert 0 <= start < len(training) - 48
            for position in range(start, start + 48):
                counts[training[position]][training[position + 1]] += 1
    assert predictions["training_token_targets"] == 80 * 4 * 48
    results = {}
    for arm in ("initial", "fitted", "bigram"):
        rows = readout(predictions["arms"][arm], (8, 64, 256))
        token_losses = []
        for inputs, row, label in zip(testing, rows, (id_ for window in labels for id_ in window)):
            if arm == "bigram":
                assert all(abs(x - math.log(y)) < 1e-6 for x, y in zip(row, counts[inputs]))
            peak = max(row)
            partition = peak + math.log(math.fsum(math.exp(x - peak) for x in row))
            token_losses.append((partition - row[label]) / math.log(2))
        results[arm] = {"mean_bits_per_byte": math.fsum(token_losses) / 512,
                        "by_window_bits_per_byte": [math.fsum(token_losses[i:i+64]) / 64
                                                    for i in range(0, 512, 64)]}
    return {
        "cases": 8,
        "target_bytes": 512,
        "arms": results,
        "fitted_fit_supported": results["fitted"]["mean_bits_per_byte"] < results["initial"]["mean_bits_per_byte"],
        "fitted_better_than_bigram": results["fitted"]["mean_bits_per_byte"] < results["bigram"]["mean_bits_per_byte"],
        "causal_projection_check": True,
        "independent_bigram_count_match": True,
        "parameters": predictions["parameter_count"],
        "training_token_targets": predictions["training_token_targets"],
        "fit_seconds": predictions["fit_seconds"],
        "final_batch_loss": predictions["final_batch_loss"],
        "initial_parameters_sha256": predictions["initial_parameters_sha256"],
        "fitted_parameters_sha256": predictions["fitted_parameters_sha256"],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    report = {}
    for task in ("eqprop", "bdh"):
        directory = args.archive / ("toy-" + task)
        identity = read(directory / "identity.json")
        assert identity["candidate_revision"] == CANDIDATE
        for name in ("input", "predictions", "gold"):
            assert identity[name + "_sha256"] == digest(directory / (name + ".json"))
        predictions = read(directory / "predictions.json")
        gold = read(directory / "gold.json")
        score = eqprop(predictions, gold) if task == "eqprop" else bdh(predictions, gold, read(directory / "input.json"))
        report[task] = {**score, "identity": identity, "runtime": predictions["runtime"]}
    print(json.dumps(report, allow_nan=False, indent=2))


if __name__ == "__main__":
    main()
