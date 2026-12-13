"""Check a frozen visual development prediction file against held-back public keys."""

from argparse import ArgumentParser
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path


def canonical(answer):
    return answer.strip().casefold().removesuffix(".")


def indexed(data):
    rows = [json.loads(line) for line in data.splitlines()]
    result = {row["id"]: row for row in rows}
    if not rows or len(result) != len(rows):
        raise ValueError("missing or duplicate frame")
    return result


def grade(keys, predictions, prior):
    if keys.keys() != predictions.keys():
        raise ValueError("key and frozen prediction ID coverage disagree")
    vocabulary = set(prior["answer_vocabulary"])
    if prior["answer"] not in vocabulary:
        raise ValueError("invalid frozen prior")
    total = Counter()
    details = []
    for case_id, key in keys.items():
        gold = key["answer"]
        if gold not in vocabulary:
            raise ValueError("official answer is outside the frozen vocabulary")
        answer = canonical(predictions[case_id]["completion"])
        valid = answer in vocabulary
        exact = valid and answer == gold
        prior_exact = prior["answer"] == gold
        split = key["source_split"]
        for part in (split, "overall"):
            total[part, "cases"] += 1
            total[part, "valid"] += valid
            total[part, "exact"] += exact
            total[part, "prior_exact"] += prior_exact
        details.append({"id": case_id, "valid": valid, "exact": exact, "prior_exact": prior_exact})
    if any(total[split, "cases"] != 4 for split in ("valA", "valB")) or total["overall", "cases"] != 8:
        raise ValueError("qualification requires exactly four scenes per development split")
    summary = {
        split: {metric: total[split, metric] for metric in ("cases", "valid", "exact", "prior_exact")}
        for split in ("valA", "valB", "overall")
    }
    return {
        "counts": summary,
        "meets_format_accuracy_and_prior_gate": (
            total["overall", "valid"] >= 7
            and total["overall", "exact"] >= 6
            and total["overall", "exact"] > total["overall", "prior_exact"]
            and all(total[split, "exact"] >= 3 for split in ("valA", "valB"))
        ),
        "paired_pixel_intervention": "separate check",
        "cases": details,
    }


def main():
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("keys", type=Path)
    cli.add_argument("predictions", type=Path)
    cli.add_argument("prior", type=Path)
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    artifacts = {name: getattr(args, name).read_bytes() for name in ("keys", "predictions", "prior")}
    result = grade(indexed(artifacts["keys"]), indexed(artifacts["predictions"]), json.loads(artifacts["prior"]))
    result["hashes"] = {name: sha256(data).hexdigest() for name, data in artifacts.items()}
    result["scorer_sha256"] = sha256(Path(__file__).read_bytes()).hexdigest()
    with args.output.open("x") as stream:
        json.dump(result, stream, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    main()
