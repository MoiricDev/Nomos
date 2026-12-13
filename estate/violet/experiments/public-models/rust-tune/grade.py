#!/usr/bin/python3
"""Adapt frozen operator predictions to the previously qualified native harness."""
import argparse
from hashlib import sha256
import importlib.util
import json
import math
import os
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve()
RUNNER = HERE.parents[2] / "composite/transfer/humaneval.py"
spec = importlib.util.spec_from_file_location("qualified_humaneval", RUNNER)
native = importlib.util.module_from_spec(spec)
spec.loader.exec_module(native)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def rows(path):
    records = [json.loads(line) for line in path.read_text().splitlines()]
    ids = [r["id"] for r in records]
    if len(ids) != len(set(ids)):
        raise ValueError(f"duplicate id in {path}")
    return {r["id"]: r for r in records}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--fixtures", type=Path, required=True)
    p.add_argument("--transfer", type=Path, required=True)
    p.add_argument("--toolchain", type=Path, required=True)
    p.add_argument("--predictions", type=Path, nargs="+", required=True)
    p.add_argument("--logits", type=Path, nargs="*")
    p.add_argument("--output", type=Path, required=True)
    args = p.parse_args()
    native.worker_required()
    if args.output.exists():
        raise ValueError("output already exists; preserve immutable prior score")
    if digest(args.fixtures / "heldout.jsonl") != "646fa0c2dd3c18cda02c41f6c9c941876e0a7ada76196204e1e934ebe7df22f8" or digest(args.fixtures / "grader/key.jsonl") != "8ef11eed6239101e5fd4538f0b4ea01307e99e79804e2136acff52176c4db86e":
        raise ValueError("frozen fixture or key digest mismatch")
    held = rows(args.fixtures / "heldout.jsonl")
    private_records = [json.loads(line)["case"] for line in (args.fixtures / "grader/key.jsonl").read_text().splitlines()]
    key = {r["id"]: r for r in private_records}
    if len(key) != len(private_records) or set(key) != set(held):
        raise ValueError("fixture and key IDs do not match")
    snapshots = {str(path): digest(path) for path in args.predictions}
    if len(snapshots) != len(args.predictions):
        raise ValueError("duplicate prediction path")
    args.output.mkdir(parents=True)
    frozen = args.output / "predictions"
    frozen.mkdir()
    predictions = {}
    for path in args.predictions:
        contents = path.read_bytes()
        if sha256(contents).hexdigest() != snapshots[str(path)]:
            raise ValueError("prediction changed while freezing")
        copy = frozen / (snapshots[str(path)] + ".jsonl")
        if not copy.exists():
            copy.write_bytes(contents)
            os.chmod(copy, 0o444)
        data, duplicates, malformed = {}, set(), 0
        for line in contents.decode("utf-8", errors="replace").splitlines():
            try:
                value = json.loads(line)
                case_id = value.get("id") if isinstance(value, dict) else None
                if case_id not in held or not isinstance(case_id, str):
                    malformed += 1
                    continue
                if case_id in data:
                    duplicates.add(case_id)
                else:
                    data[case_id] = value
            except (ValueError, TypeError):
                malformed += 1
        for case_id in held:
            value = data.get(case_id)
            if (case_id in duplicates or not isinstance(value, dict)
                    or set(value) != {"id", "operator"}
                    or value["operator"] not in held[case_id]["choices"]):
                data[case_id] = {"id": case_id, "operator": None}
        predictions[str(path)] = {"data": data, "malformed_or_unknown_rows": malformed,
                                  "duplicate_ids": sorted(duplicates)}
    logit_snapshots, logits = {}, []
    if args.logits:
        if len(args.logits) != len(args.predictions):
            raise ValueError("provide one logits file per prediction file")
        for path in args.logits:
            contents = path.read_bytes()
            checksum = sha256(contents).hexdigest()
            logit_snapshots[str(path)] = checksum
            copy = frozen / (checksum + ".jsonl")
            if not copy.exists():
                copy.write_bytes(contents)
                os.chmod(copy, 0o444)
            parsed = {}
            for line in contents.decode("utf-8").splitlines():
                item = json.loads(line)
                case_id = item["id"]
                if case_id not in held or case_id in parsed:
                    raise ValueError("invalid or duplicate logits ID")
                values = item["logits"]
                if set(values) != set(held[case_id]["choices"]) or any(not isinstance(x, (int, float)) or not math.isfinite(x) for x in values.values()):
                    raise ValueError("invalid logits")
                parsed[case_id] = values
            if set(parsed) != set(held):
                raise ValueError("logits IDs do not cover heldout")
            logits.append(parsed)
    fixture_hash = digest(args.fixtures / "heldout.jsonl")
    key_hash = digest(args.fixtures / "grader/key.jsonl")
    details = []
    with TemporaryDirectory(prefix="rust-tune-native-", dir=args.output) as tmp:
        evaluator = native.NativeCargo(args.transfer, args.toolchain, Path(tmp))
        for index, (case_id, question) in enumerate(held.items()):
            item = key[case_id]
            target, task, pos = item["target"], item["task"], item["position"]
            body = task["reference"]
            if question["prefix"] != task["prefix"] + body[:pos] or question["suffix"] != body[pos + len(target):]:
                raise ValueError("fixture does not reconstruct canonical task")
            if len(question["choices"]) != 2 or target not in question["choices"]:
                raise ValueError("unexpected choices")
            alternate = next(x for x in question["choices"] if x != target)
            # Both full bodies have exactly the upstream outer closing brace.
            canonical_result = evaluator.evaluate(task, native.strip_closure(body), f"case-{index}-canonical")
            result = evaluator.evaluate(task, native.strip_closure(body[:pos] + alternate + body[pos+len(target):]), f"case-{index}")
            details.append({"id": case_id, "target": target, "alternate": alternate, "canonical_native": canonical_result, "alternate_native": result})
    if (snapshots != {str(path): digest(path) for path in args.predictions}
            or any(digest(frozen / (value + ".jsonl")) != value for value in snapshots.values())
            or logit_snapshots != {str(path): digest(path) for path in (args.logits or [])}
            or any(digest(frozen / (value + ".jsonl")) != value for value in logit_snapshots.values())
            or fixture_hash != digest(args.fixtures / "heldout.jsonl")
            or key_hash != digest(args.fixtures / "grader/key.jsonl")):
        raise ValueError("inputs changed during grading")
    result = {"fixture_sha256": fixture_hash, "key_sha256": key_hash, "prediction_sha256": snapshots, "n": len(held), "cases": details, "arms": {}}
    result["logit_sha256"] = logit_snapshots
    for name, parsed in predictions.items():
        data = parsed["data"]
        scores = []
        for case in details:
            op = data[case["id"]]["operator"]
            verdict = ("invalid" if op is None else case["canonical_native"] if op == case["target"] else case["alternate_native"])
            scores.append({"id": case["id"], "exact": op == case["target"], "native": verdict})
        result["arms"][name] = {"exact": sum(x["exact"] for x in scores), "pass": sum(x["native"] == "pass" for x in scores), "malformed_or_unknown_rows": parsed["malformed_or_unknown_rows"], "duplicate_ids": parsed["duplicate_ids"], "cases": scores}
        result["arms"][name]["families"] = {}
        for family in ("arithmetic", "comparison"):
            ids = {c["id"] for c in details if (c["target"] in ("+", "-")) == (family == "arithmetic")}
            subset = [c for c in scores if c["id"] in ids]
            result["arms"][name]["families"][family] = {"n": len(subset), "pass": sum(x["native"] == "pass" for x in subset), "exact": sum(x["exact"] for x in subset)}
    result["paired_vs_first"] = {}
    names = list(predictions)
    reference = result["arms"][names[0]]["cases"]
    for name in names[1:]:
        other = result["arms"][name]["cases"]
        pairs = [(a["native"] == "pass", b["native"] == "pass") for a, b in zip(reference, other)]
        wins = sum(not a and b for a, b in pairs)
        losses = sum(a and not b for a, b in pairs)
        n = wins + losses
        p = sum(math.comb(n, k) for k in range(wins, n + 1)) / 2**n if n else 1.0
        families = {}
        for family in ("arithmetic", "comparison"):
            subset = [pair for pair, case in zip(pairs, details) if (case["target"] in ("+", "-")) == (family == "arithmetic")]
            families[family] = {"both_pass": sum(a and b for a, b in subset), "both_fail": sum(not a and not b for a, b in subset), "wins": sum(not a and b for a, b in subset), "losses": sum(a and not b for a, b in subset)}
        result["paired_vs_first"][name] = {"wins": wins, "losses": losses, "both_pass": sum(a and b for a, b in pairs), "both_fail": sum(not a and not b for a, b in pairs), "one_sided_sign_p": p, "families": families}
    if logits:
        per_arm = []
        for arm in logits:
            metrics = []
            for case in details:
                values = arm[case["id"]]
                margin = values[case["target"]] - values[case["alternate"]]
                loss = max(-margin, 0) + math.log1p(math.exp(-abs(margin)))
                metrics.append({"id": case["id"], "margin": margin, "loss": loss})
            per_arm.append(metrics)
        for name, metrics in zip(names, per_arm):
            result["arms"][name]["mean_restricted_log_loss"] = sum(x["loss"] for x in metrics) / len(metrics)
            result["arms"][name]["mean_target_margin"] = sum(x["margin"] for x in metrics) / len(metrics)
        for name, metrics in zip(names[1:], per_arm[1:]):
            result["paired_vs_first"][name]["mean_log_loss_delta"] = sum(b["loss"] - a["loss"] for a, b in zip(per_arm[0], metrics)) / len(metrics)
            result["paired_vs_first"][name]["mean_margin_delta"] = sum(b["margin"] - a["margin"] for a, b in zip(per_arm[0], metrics)) / len(metrics)
    (args.output / "scores.json").write_text(json.dumps(result, sort_keys=True, indent=2) + "\n")


if __name__ == "__main__":
    main()
