#!/usr/bin/env python3
"""Run the frozen answer-free withdrawal prompts through the local text model."""

import argparse
from pathlib import Path
import re

from inference import inference
from media import digest, read_json, seal, wire

REQUEST_ID = re.compile(r"(?:3blue1brown|kurzgesagt|veritasium)-wd-0[1-8]\."
                        r"(?:full|target_removed|unrelated_removed|prior)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("requests", type=Path)
    parser.add_argument("expected_sha256")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if digest(args.requests) != args.expected_sha256:
        raise ValueError("withdrawal request file differs from its frozen digest")
    requests = read_json(args.requests)
    if not isinstance(requests, list) or not 4 <= len(requests) <= 96 or len(requests) % 4:
        raise ValueError("invalid withdrawal request count")
    ids = set()
    for row in requests:
        if (set(row) != {"id", "prompt", "max_new_tokens"} or not REQUEST_ID.fullmatch(row["id"])
                or row["id"] in ids or row["max_new_tokens"] != 96 or not 1 <= len(row["prompt"].encode()) <= 8192):
            raise ValueError("invalid request or generation budget")
        ids.add(row["id"])
    for identity in {item.rsplit(".", 1)[0] for item in ids}:
        if {item.rsplit(".", 1)[1] for item in ids if item.startswith(identity + ".")} != {
            "full", "target_removed", "unrelated_removed", "prior",
        }:
            raise ValueError("missing matched withdrawal arm")

    args.output.mkdir(mode=0o700)
    predictions = inference("text", requests, args.output / "native")
    receipt = args.output / "native/receipt.json"
    prediction_file = args.output / "native/predictions.jsonl"
    seal(args.output / "terminal.json", wire({
        "schema": "violet-film-withdrawal-candidate-v1",
        "candidate_sha256": digest(Path(__file__)), "requests_sha256": args.expected_sha256,
        "native_receipt_sha256": digest(receipt),
        "native_predictions_sha256": digest(prediction_file) if prediction_file.is_file() else None,
        "enrolled": len(requests), "returned": len(predictions),
    }))
    print(digest(args.output / "terminal.json"))


if __name__ == "__main__":
    main()
