"""Prepare and score the RWKV-7 Pile state-carry development panel."""

import argparse
import json
from pathlib import Path


def prepare(root, output):
    from prepare import prepare_text
    from tokenizers import Tokenizer

    tokenizer = Tokenizer.from_file(str(root / "tokenizer.json"))

    def encode(text):
        return tokenizer.encode(text, add_special_tokens=False).ids

    prepare_text(root, output, "pile", encode)


def score(root, output):
    import base64
    import numpy as np

    keys = json.loads((root / "pile-key.json").read_text())
    results = json.loads((root / "predictions.json").read_text())
    arms = ("carry", "reset", "unchunked")
    observations = []
    for row, key in zip(results, keys, strict=True):
        assert row["id"] == key["id"]
        assert set(row["logits"]) == set(arms)
        logits = {
            arm: np.frombuffer(base64.b64decode(row["logits"][arm], validate=True), dtype="<f4").astype(np.float64)
            for arm in arms
        }
        assert all(vector.shape == (50304,) and np.isfinite(vector).all() for vector in logits.values())
        target = key["target"]
        assert 0 <= target < 50304
        exact = {arm: int(vector.argmax()) == target for arm, vector in logits.items()}
        nll = {arm: float(np.logaddexp.reduce(vector) - vector[target]) for arm, vector in logits.items()}
        observations.append({
            "id": row["id"],
            "source_row": key["row"],
            "exact": exact,
            "negative_log_likelihood": nll,
            "argmax_agreement": bool(logits["carry"].argmax() == logits["unchunked"].argmax()),
            "max_absolute_logit_difference": float(np.max(np.abs(logits["carry"] - logits["unchunked"]))),
        })
    assert len(observations) == 8
    summary = {
        "units": len(observations),
        "exact": {arm: sum(row["exact"][arm] for row in observations) for arm in arms},
        "mean_nll": {
            arm: sum(row["negative_log_likelihood"][arm] for row in observations) / len(observations)
            for arm in arms
        },
        "carry_nll_wins": sum(
            row["negative_log_likelihood"]["carry"] < row["negative_log_likelihood"]["reset"]
            for row in observations
        ),
        "carry_unchunked_argmax_agreement": sum(row["argmax_agreement"] for row in observations),
        "carry_unchunked_max_logit_gap": max(row["max_absolute_logit_difference"] for row in observations),
        "observations": observations,
    }
    output.write_text(json.dumps(summary, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("prepare", "score"))
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    {"prepare": prepare, "score": score}[args.command](args.root, args.output)


if __name__ == "__main__":
    main()
