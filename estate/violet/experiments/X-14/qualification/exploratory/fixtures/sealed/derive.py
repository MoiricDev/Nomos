"""Derive fresh expected answers from the synthetic catalogue before inference.

Adapted from Terra's independent check_challenge catalogue traversal.
The independent verification at ../../terra/verification.md names that checker.
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def load(name):
    return [json.loads(line) for line in (ROOT / name).read_text().splitlines()]


def main():
    corpus = load("corpus.jsonl")
    index = {r["id"]: r for r in corpus}
    questions = load("questions.jsonl")
    assert len(index) == len(corpus)
    assert len({q["family"] for q in questions}) == len(questions)
    for question in questions:
        scopes = [r for r in corpus if r["scope"] == question["scope"]]
        inventories = [r for r in scopes if r["type"] == "inventory"]
        assert len(inventories) == 1
        inventory = inventories[0]
        assert inventory["coverage"] == "complete"
        ids = inventory["receipts"]
        assert len(ids) <= 1
        assert sorted(ids) == sorted(r["id"] for r in scopes if r["type"] == "receipt")
        if not ids:
            conclusion, evidence = "unknown", [inventory["id"]]
        else:
            receipt = index[ids[0]]
            assert receipt["scope"] == question["scope"] and receipt["finalized"]
            assert receipt["type"] == "receipt" and receipt["verdict"] in ("passed", "failed")
            conclusion, evidence = receipt["verdict"], [inventory["id"], receipt["id"]]
        print(json.dumps(dict(id=question["id"], conclusion=conclusion, evidence=evidence),
                         sort_keys=True))


if __name__ == "__main__":
    main()
