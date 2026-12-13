"""Score frozen typed candidate responses and exercise both score outcomes."""
import argparse
from hashlib import sha256
import json
from math import fsum, isfinite
from pathlib import Path
import statistics


def rows(path):
    records = {}
    for line in path.read_text().splitlines():
        item = json.loads(line)
        key = item["id"]
        if not isinstance(key, str) or not key or key in records:
            raise ValueError(f"invalid or duplicate ID in {path}")
        records[key] = item
    if len(records) != 16:
        raise ValueError(f"expected 16 rows in {path}; got {len(records)}")
    return records


def finite_number(value):
    return type(value) in {int, float} and isfinite(value)


def value(row, kind, allow_abstention=False):
    prediction = row["prediction"]
    field = "embedding" if kind == "latent_embedding" else "answer"
    if set(row) != {"id", "prediction"} or set(prediction) != {"kind", field}:
        raise ValueError("invalid prediction envelope")
    if prediction["kind"] != kind:
        raise ValueError(f"expected typed prediction {kind}")
    result = prediction[field]
    if result is None and allow_abstention and kind != "latent_embedding":
        return result
    if kind == "latent_embedding":
        valid = isinstance(result, list) and len(result) == 192 and all(map(finite_number, result))
    elif kind == "boolean_answer":
        valid = type(result) is bool
    else:
        valid = finite_number(result)
    if not valid:
        raise ValueError(f"invalid value for {kind}")
    return result


def mse(left, right):
    return fsum((a - b) ** 2 for a, b in zip(left, right, strict=True)) / len(left)


def pair_scores(actual, expected, kind):
    if kind == "latent_embedding":
        return [mse(a, b) for a, b in zip(actual, expected, strict=True)]
    return [a is not None and a == b for a, b in zip(actual, expected, strict=True)]


def readback(path):
    data = path.read_bytes()
    return sha256(data).hexdigest()


def timing(path):
    result = {}
    for line in path.read_text().splitlines():
        if not line.startswith("{"):
            continue
        data = json.loads(line)
        if "inference_seconds" in data:
            result.setdefault("per_case", []).append(data["inference_seconds"])
        if "load_seconds" in data:
            result["load_seconds"] = data["load_seconds"]
    times = result.pop("per_case")
    if len(times) != 16:
        raise ValueError("incomplete per-case timing")
    result["inference_total_seconds"] = fsum(times)
    result["inference_median_seconds"] = statistics.median(times)
    return result


def summarize(actual, expected, kind):
    values = pair_scores(actual, expected, kind)
    if kind == "latent_embedding":
        return {"mean_mse": fsum(values) / len(values), "per_case_mse": values}
    return {"correct": sum(values), "abstentions": actual.count(None)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("boolean_answer", "numeric_answer", "latent_embedding"))
    parser.add_argument("cases", type=Path)
    parser.add_argument("references", type=Path)
    parser.add_argument("prefix", nargs="+", type=Path)
    args = parser.parse_args()
    cases = rows(args.cases)
    references = rows(args.references)
    if references.keys() != cases.keys():
        raise ValueError("reference and case IDs differ")
    kind = args.kind
    if kind == "latent_embedding":
        expected = [value(references[key], kind) for key in cases]
        wrong = [*expected[1:], expected[0]]
        if not all(pair_scores(wrong, expected, kind)):
            raise ValueError("incorrect trajectory targets unexpectedly coincide")
    else:
        expected = [references[key]["answer"] for key in cases]
        wrong = [not item for item in expected] if kind == "boolean_answer" else [item + 1 for item in expected]
        if any(pair_scores(wrong, expected, kind)):
            raise ValueError("an incorrect answer passed")
    results = {
        "cases": len(expected),
        "cases_sha256": readback(args.cases),
        "references_sha256": readback(args.references),
        "known_correct": summarize(expected, expected, kind),
        "known_incorrect": summarize(wrong, expected, kind),
        "arms": {},
    }
    if kind == "boolean_answer":
        results["constant_true"] = summarize([True] * len(expected), expected, kind)
    if kind == "numeric_answer":
        results["last_number_in_question"] = summarize(
            [last_number(item["case"]["question"]) for item in cases.values()], expected, kind)
    for prefix in args.prefix:
        prediction = prefix.with_suffix(".predictions.jsonl")
        worker = prefix.with_suffix(".worker.json")
        diagnostics = prefix.with_suffix(".stderr")
        receipt = json.loads(worker.read_text())
        if receipt["status"] != "passed":
            raise ValueError(f"failed worker for {prefix}")
        digest = readback(prediction)
        supplied = rows(prediction)
        if supplied.keys() != cases.keys():
            raise ValueError(f"predicted IDs differ from input IDs for {prefix}")
        actual = [value(supplied[key], kind, allow_abstention=True) for key in cases]
        arm = summarize(actual, expected, kind)
        arm.update(timing(diagnostics))
        arm.update({"source_revision": receipt["source_revision"],
                    "worker_seconds": receipt["elapsed_seconds"],
                    "worker_sha256": readback(worker),
                    "prediction_sha256": digest,
                    "diagnostics_sha256": readback(diagnostics)})
        if digest != readback(prediction):
            raise ValueError(f"predictions changed during scoring for {prefix}")
        results["arms"][prefix.name] = arm
    print(json.dumps(results, indent=2, allow_nan=False))


def last_number(text):
    import re

    numbers = re.findall(r"-?\d+\.?\d*", text.replace(",", ""))
    return float(numbers[-1]) if numbers else None


if __name__ == "__main__":
    main()
