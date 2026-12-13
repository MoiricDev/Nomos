"""Grade exact scalar recurrence and next-token controls."""

import base64
import json
import math
from pathlib import Path
import sys


def sigmoid(value):
    return 1 / (1 + math.exp(-value))


def slstm(predictions, cases):
    rows = []
    for prediction, case in zip(predictions, cases, strict=True):
        assert prediction["id"] == case["id"]
        cell, normalizer = 0.0, 0.0
        expected = []
        for i, f, z, o in case["gates"]:
            cell = sigmoid(f) * cell + math.exp(i) * math.tanh(z)
            normalizer = sigmoid(f) * normalizer + math.exp(i)
            expected.append(sigmoid(o) * cell / normalizer)
        errors = [abs(estimate - exact) for estimate, exact
                  in zip(prediction["hidden"], expected, strict=True)]
        rows.append({"id": case["id"], "max_error": max(errors), "reset": prediction["reset"],
                     "final_exact": expected[-1], "final_native": prediction["hidden"][-1]})
    assert len(rows) == 8
    return {"units": len(rows), "max_error": max(row["max_error"] for row in rows), "cases": rows,
            "reset_exact": sum(row["reset"] == 0 for row in rows)}


def g1(predictions, keys):
    import numpy as np

    rows = []
    arms = ("carry", "reset", "full")
    for prediction, key in zip(predictions, keys, strict=True):
        assert prediction["id"] == key["id"] and prediction["logits"].keys() == set(arms)
        target = key["next"]
        logits = {arm: np.frombuffer(base64.b64decode(prediction["logits"][arm], validate=True),
                                     dtype="<f4").astype(np.float64) for arm in arms}
        assert all(values.shape == (65536,) and np.isfinite(values).all() for values in logits.values())
        top = {arm: int(logits[arm].argmax()) for arm in arms}
        losses = {arm: float(logits[arm][top[arm]] + np.log(np.exp(logits[arm] - logits[arm][top[arm]]).sum())
                             - logits[arm][target]) for arm in arms}
        rows.append({"id": key["id"], "source_row": key["row"], "target": target,
                     "top": top, "nll": losses,
                     "parity": float(np.abs(logits["carry"] - logits["full"]).max())})
    assert len(rows) == 4
    return {"units": len(rows), "cases": rows,
            "top1": {arm: sum(row["top"][arm] == row["target"] for row in rows) for arm in arms},
            "mean_nll": {arm: math.fsum(row["nll"][arm] for row in rows) / len(rows) for arm in arms},
            "carry_wins": sum(row["nll"]["carry"] < row["nll"]["reset"] for row in rows),
            "parity_top1_agreement": sum(row["top"]["carry"] == row["top"]["full"] for row in rows),
            "max_logit_difference": max(row["parity"] for row in rows)}


def main():
    arm, prediction_path, key_path = sys.argv[1:]
    read = lambda path: json.loads(Path(path).read_text())
    result = {"g1": g1, "slstm": slstm}[arm](read(prediction_path), read(key_path))
    print(json.dumps(result, sort_keys=True, allow_nan=False))


if __name__ == "__main__":
    main()
