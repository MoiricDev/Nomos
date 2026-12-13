"""Replay frozen editing inputs and grade the same-checkpoint schedule comparison."""

import argparse
from collections import defaultdict
import json
import math
import os
from pathlib import Path
import random
from statistics import mean
import subprocess
from time import monotonic_ns

from campaign import FAMILIES, SEEDS, check_edit, digest, encoded, score_one

HELDOUT = "d54ff8b69223808f77432be1ee656e2722be73a7dbeec7e5d343a8bbe1540843"
ARMS = ("one_at_a_time", "all_at_once", "flow_greedy", "confidence_greedy",
        "flow_sampled", "confidence_sampled")
BASELINE = ARMS[0]


def read_checked(path, expected):
    raw = path.read_bytes()
    if digest(raw) != expected:
        raise ValueError(f"frozen content changed: {path.name}")
    return raw


def save(path, data):
    with path.open("xb") as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    path.chmod(0o400)
    return digest(data)


def manifest_for(campaign):
    manifest = json.loads(read_checked(campaign / "manifest.json", HELDOUT))
    read_checked(FAMILIES / "reference.py", manifest["oracle_sha256"])
    return manifest


def config_path(campaign, manifest, arm, seed):
    path = campaign / "configs" / f"editing-{arm}-{seed}.json"
    read_checked(path, manifest["configs"][path.name])
    return path


def run(campaign, output, binary):
    manifest = manifest_for(campaign)
    output.mkdir(mode=0o700)
    binary = binary.resolve(strict=True)
    binary_hash = digest(binary.read_bytes())
    files = {}
    for seed in SEEDS:
        for arm in ("masked", "grammar"):
            config = config_path(campaign, manifest, arm, seed)
            flags = ["--compare-release-schedules"] if arm == "masked" else []
            command = [
                "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
                "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
                "--ro-bind", "/usr", "/usr", "--symlink", "/usr/lib64", "/lib64",
                "--ro-bind", str(binary), "/entry",
                "--ro-bind", str(config), "/config.json", "--remount-ro", "/",
                "--chdir", "/", "--", "/entry", "/config.json", *flags,
            ]
            result = subprocess.run(command, stdin=subprocess.DEVNULL,
                                    capture_output=True, timeout=45, check=False)
            name = f"{arm}-{seed}"
            files[f"{name}.json"] = save(output / f"{name}.json", result.stdout)
            if result.stderr:
                save(output / f"{name}.stderr", result.stderr)
            if result.returncode or result.stderr:
                raise RuntimeError(f"candidate process failed: {name}, exit {result.returncode}")
    if digest(binary.read_bytes()) != binary_hash:
        raise ValueError("binary changed during replay")
    save(output / "freeze.json", encoded({
        "manifest_sha256": HELDOUT, "binary_sha256": binary_hash, "files": files,
    }) + b"\n")


def check_schedule(arms, queries):
    if set(arms) != set(ARMS):
        raise ValueError("release arm coverage changed")
    query_ids = [row["id"] for row in queries]
    if any([row["id"] for row in arms[arm]] != query_ids for arm in ARMS):
        raise ValueError("release query identities changed")
    for query, *rows in zip(queries, *(arms[arm] for arm in ARMS), strict=True):
        masks = query["input"]["template"].count(None)
        base, once, *crossed = rows
        if base["releases"] != [1] * masks or once["releases"] != [masks]:
            raise ValueError("one-at-a-time or one-call schedule changed")
        if not all(row["releases"] == crossed[0]["releases"] for row in crossed):
            raise ValueError("crossed arms differed in release counts")
        for row in rows:
            releases = row["releases"]
            remaining = masks
            compute = 0
            if not 1 <= len(releases) <= 3:
                raise ValueError("invalid release depth")
            for count in releases:
                if type(count) is not int or not 0 <= count <= remaining or remaining == 0:
                    raise ValueError("invalid release count")
                compute += remaining
                remaining -= count
            if remaining or row["calls"] != len(releases) or row["rows"] != compute:
                raise ValueError("incomplete release or inconsistent work")
        if sum(count > 0 for count in crossed[0]["releases"]) == 1:
            if (crossed[0]["program"] != once["program"]
                    or crossed[1]["program"] != once["program"]
                    or crossed[2]["program"] != crossed[3]["program"]):
                raise ValueError("route equivalence failed for a single release")


def grade(campaign, run_dir, target):
    manifest = manifest_for(campaign)
    sealed = read_checked(campaign / "sealed-answer-key.json", manifest["sealed_sha256"])
    truth = json.loads(sealed)["editing"]
    freeze = json.loads((run_dir / "freeze.json").read_bytes())
    names = {f"{arm}-{seed}.json" for arm in ("masked", "grammar") for seed in SEEDS}
    if freeze["manifest_sha256"] != HELDOUT or set(freeze["files"]) != names:
        raise ValueError("prediction freeze coverage changed")
    output = {}
    for seed in SEEDS:
        masking = json.loads(config_path(campaign, manifest, "masked", seed).read_bytes())
        grammar = json.loads(config_path(campaign, manifest, "grammar", seed).read_bytes())
        masked_file = f"masked-{seed}.json"
        grammar_file = f"grammar-{seed}.json"
        masked = json.loads(read_checked(run_dir / masked_file, freeze["files"][masked_file]))
        reference = json.loads(read_checked(run_dir / grammar_file, freeze["files"][grammar_file]))
        fitted = masked["result"]
        checkpoint = fitted["checkpoint"]
        if ([len(layer) for layer in checkpoint] != [2640, 24, 72, 3]
                or not all(math.isfinite(x) for layer in checkpoint for x in layer)
                or fitted["parameter_count"] != 2739 or fitted["training_updates"] != 320
                or fitted["arm"] != "release_schedules"):
            raise ValueError("fitted architecture or budget changed")
        if {masked["device"], reference["device"]} != {"candle-cpu"}:
            raise ValueError("unexpected device")
        queries = masking["workload"]["queries"]
        if grammar["workload"]["queries"] != queries:
            raise ValueError("grammar and learned arms did not receive equal queries")
        arms = fitted["arms"]
        check_schedule(arms, queries)
        predictions = {}
        for arm, guesses in arms.items():
            result = {k: fitted[k] for k in ("study", "training_ns", "training_updates", "parameter_count")}
            predictions[arm] = (masking, {**masked, "result": {
                **result, "arm": "masked", "predictions": guesses,
            }})
        predictions["grammar"] = grammar, reference
        # Warm the original validator once, then rotate timed arm order per case.
        first = reference["result"]["predictions"][0]
        check_edit(queries[0], truth[0], first)
        order = tuple(predictions)
        times = defaultdict(dict)
        for index, (query, answer) in enumerate(zip(queries, truth, strict=True)):
            if query["id"] != answer["id"]:
                raise ValueError("validator cases are out of order")
            for arm in order[index % len(order):] + order[:index % len(order)]:
                guess = predictions[arm][1]["result"]["predictions"][index]
                start = monotonic_ns()
                check_edit(query, answer, guess)
                times[arm][query["id"]] = monotonic_ns() - start
        details = {}
        for arm, (config, result) in predictions.items():
            metrics = score_one(config, result, truth, times[arm], manifest["editing_deadline_ns"])
            dropped = ("scores", "dense_forward_macs", "elapsed_ns")
            details[arm] = {k: v for k, v in metrics.items() if k not in dropped}
            details[arm]["shift_success"] = mean(row["success"] for name, row in
                                                metrics["coverage"].items()
                                                if name.startswith("shifted_environment/"))
            details[arm]["success_by_blank_count"] = {
                str(n): mean(metrics["scores"][query["id"]] for query in queries
                             if query["input"]["template"].count(None) == n)
                for n in sorted({query["input"]["template"].count(None) for query in queries})
            }
            details[arm]["mean_calls"] = mean(row["calls"] for row in arms[arm]) if arm in arms else 0.
            details[arm]["mean_rows"] = mean(row["rows"] for row in arms[arm]) if arm in arms else 0.
            details[arm]["raw_success"] = mean(metrics["scores"].values())
        output[str(seed)] = {
            "checkpoint_sha256": digest(encoded(checkpoint)),
            "validation_ns": dict(times),
            "arms": details,
        }
    rng = random.Random(89)
    draws = [rng.choices(tuple(output), k=len(output)) for _ in range(10_000)]
    summary = {}
    for arm in (*ARMS, "grammar"):
        pairs = {seed: run["arms"][arm]["primary"] - run["arms"][BASELINE]["primary"]
                 for seed, run in output.items()}
        interval = sorted(mean(pairs[seed] for seed in draw) for draw in draws)
        summary[arm] = {
            "primary_mean": mean(run["arms"][arm]["primary"] for run in output.values()),
            "shift_mean": mean(run["arms"][arm]["shift_success"] for run in output.values()),
            "deadline_mean": mean(run["arms"][arm]["equal_deadline_success"] for run in output.values()),
            "paired_gain": mean(pairs.values()),
            "seed_resample_95": [interval[249], interval[9749]],
            "p95_combined_ns_mean": mean(run["arms"][arm]["p95_propose_and_validate_ns"]
                                        for run in output.values()),
            "mean_calls": mean(run["arms"][arm]["mean_calls"] for run in output.values()),
            "mean_rows": mean(run["arms"][arm]["mean_rows"] for run in output.values()),
            "invalid": sum(run["arms"][arm]["invalid"] for run in output.values()),
            "meets_local_criterion": all(
                run["arms"][arm]["primary"] >= run["arms"][BASELINE]["primary"]
                and run["arms"][arm]["shift_success"] >= run["arms"][BASELINE]["shift_success"]
                and run["arms"][arm]["equal_deadline_success"] >= run["arms"][BASELINE]["equal_deadline_success"]
                and run["arms"][arm]["invalid"] == 0
                and run["arms"][arm]["p95_propose_and_validate_ns"]
                <= 0.9 * run["arms"][BASELINE]["p95_propose_and_validate_ns"]
                for run in output.values()),
        }
    save(target, encoded({
        "schema": "violet-release-schedule-study-v1", "identity": freeze,
        "scorer_sha256": digest(Path(__file__).read_bytes()),
        "cases": len(truth), "deadline_ns": manifest["editing_deadline_ns"],
        "summary": summary, "seeds": output,
    }) + b"\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("run", "grade"))
    for name in ("campaign", "run_dir", "binary_or_grade"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    (run if args.mode == "run" else grade)(args.campaign, args.run_dir, args.binary_or_grade)


if __name__ == "__main__":
    main()
