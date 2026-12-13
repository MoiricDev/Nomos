"""Score frozen H1 development outputs against independently held native endpoints."""
import argparse
from collections import Counter, defaultdict
from decimal import Decimal
import json
from pathlib import Path
import re
from statistics import median

from dev_frame import PALETTE
from run_lane import ARMS, encode, file_hash, write_new


def rows(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def normalized(text):
    return " ".join(text.split())


def cogs_errors(gold, output):
    split = lambda value: set(re.split(r" AND | ; ", normalized(value)))
    expected = split(gold)
    submitted = split(output)
    heads = lambda terms: {term.split(" ( ")[0] for term in terms}
    return {
        "predicate_or_role_heads_missing": len(heads(expected) - heads(submitted)),
        "predicate_or_role_heads_extra": len(heads(submitted) - heads(expected)),
        "wrong_binding_operators": sum(head in heads(submitted) for head in heads(expected - submitted)),
    }


def score(frame, frozen, output):
    key = {(r["dataset"], r["id"]): r for r in rows(frame)}
    prediction_file = frozen / "predictions.jsonl"
    identity = json.loads((frozen / "identity.json").read_text())
    digests = {name: file_hash(frozen / name) for name in ("predictions.jsonl", "timing.jsonl")}
    for name, value in digests.items():
        if identity[name.replace(".jsonl", "_sha256")] != value:
            raise ValueError("frozen outputs failed identity check")
    seen, matrix, results, scores, answers = set(), defaultdict(Counter), [], {}, {}
    for pred in rows(prediction_file):
        ident = (pred["dataset"], pred["id"])
        target = key[ident]
        arm, value = pred["arm"], pred["prediction"]
        if (*ident, arm) in seen or arm not in ARMS:
            raise ValueError("prediction repeats a root or has an unknown arm")
        seen.add((*ident, arm))
        view = (pred["dataset"], target["group"], target["variant"], arm)
        counts = matrix[view]
        counts["attempted"] += 1
        counts[pred["status"]] += 1
        counts["program_emitted"] += pred["program"] is not None
        gold = target["gold"]
        correct = False
        if pred["status"] == "answered":
            if pred["dataset"] == "conceptarc":
                counts["grid_total"] += len(gold)
                if type(value) is list and len(value) == len(gold):
                    counts["grid_correct"] += sum(x == y for x, y in zip(value, gold))
                    correct = value == gold
            elif pred["dataset"] == "cogs" and type(value) is str:
                correct = normalized(value) == normalized(gold)
                counts.update(cogs_errors(gold, value))
            else:
                correct = value == gold
        elif pred["dataset"] == "conceptarc":
            counts["grid_total"] += len(gold)
        counts["correct"] += correct
        scores[(*ident, arm)] = correct
        answers[(pred["dataset"], target["root"], target["variant"], arm)] = (correct, value)
        results.append({k: target[k] for k in ("dataset", "group", "root", "variant", "id")} |
                       {"arm": arm, "status": pred["status"], "correct": correct})
    expected = {(*ident, arm) for ident in key for arm in ARMS}
    if seen != expected:
        raise ValueError("paired outcome denominators do not match the public development frame")
    timings = rows(frozen / "timing.jsonl")
    summary = defaultdict(Counter)
    for (dataset, _group, variant, arm), tally in matrix.items():
        summary[(dataset, variant, arm)].update(tally)
    for ident in key:
        for on, off in (("flat_on", "flat_off"), ("structured_on", "structured_off"),
                        ("structured_on", "general_control")):
            variant = key[ident]["variant"]
            candidate, competitor = scores[(*ident, on)], scores[(*ident, off)]
            summary[(ident[0], variant, f"{on}_vs_{off}")][
                "win" if candidate > competitor else "loss" if candidate < competitor else "tie"] += 1

    pairs = defaultdict(Counter)
    source_variant = {
        "palette": "official_dev", "reverse": "official_dev", "synonym": "official_dev",
        "whitespace": "official_dev", "passive": "noop", "role_swap": "noop",
        "changed_rule": "noop", "count_present": "count_absent",
    }
    for (dataset, root, variant, arm), (correct, value) in answers.items():
        if variant not in source_variant:
            continue
        prior_correct, prior = answers[(dataset, root, source_variant[variant], arm)]
        tally = pairs[(dataset, variant, arm)]
        tally["pairs"] += 1
        tally["both_correct"] += correct and prior_correct
        if prior is None or value is None:
            continue
        tally["both_answered"] += 1
        if variant == "palette":
            consistent = value == [[[PALETTE[pixel] for pixel in row] for row in grid] for grid in prior]
        elif variant == "reverse":
            consistent = value == [[row[::-1] for row in grid] for grid in prior]
        elif variant == "count_present":
            consistent = prior.isdigit() and value.isdigit() and int(value) > int(prior)
        elif variant in {"changed_rule", "role_swap", "passive"}:
            consistent = value != prior and correct and prior_correct
        else:
            consistent = value == prior
        tally["expected_behavior"] += consistent

    def records(array, labels):
        return [dict(zip(labels, fields)) | dict(counter) for fields, counter in sorted(array.items())]

    output.mkdir(mode=0o700)
    write_new(output / "result.json", encode({
        "scope": "disjoint_public_development_and_generated_controls",
        "scorer_sha256": file_hash(Path(__file__)),
        "keys_sha256": file_hash(frame),
        **digests,
        "median_start_and_run_ms": float(Decimal(median(r["elapsed_ns"] for r in timings)) / 1_000_000),
        "max_request_bytes": max(r["request_bytes"] for r in timings),
        "max_answer_bytes": max(r["answer_bytes"] or 0 for r in timings),
        "by_dataset_variant": records(summary, ("dataset", "variant", "measure")),
        "by_group": records(matrix, ("dataset", "group", "variant", "arm")),
        "paired_controls": records(pairs, ("dataset", "variant", "arm")),
    }))
    write_new(output / "item_scores.jsonl", b"".join(map(encode, results)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("key", type=Path)
    parser.add_argument("frozen", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    score(args.key, args.frozen, args.output)
