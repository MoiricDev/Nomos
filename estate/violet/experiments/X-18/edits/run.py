"""Fit and freeze the X-18 candidates in separate bounded sandbox processes."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

COUNTS = {"train": 384, "dev": 48, "test": 144}
MODES = {"denoise", "mask", "prefix"}
PREDICTIONS_PER_CASE = 46
DEADLINE_NS = 20_000_000


def digest(data):
    return hashlib.sha256(data).hexdigest()


def save(path, data):
    with path.open("xb") as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    path.chmod(0o400)


def invoke(binary, args, data, checkpoint=None):
    command = [
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
        "--ro-bind", "/usr", "/usr", "--symlink", "/usr/lib64", "/lib64",
        "--ro-bind", str(binary), "/entry",
    ]
    if checkpoint is not None:
        command.extend(("--ro-bind", str(checkpoint), "/weights"))
    command.extend(("--remount-ro", "/", "--chdir", "/", "--", "/entry", *args))
    started = time.perf_counter()
    result = subprocess.run(command, input=data, capture_output=True, timeout=45)
    if result.returncode:
        raise RuntimeError(f"candidate exit {result.returncode}: {result.stderr[:1000]!r}")
    return result.stdout, result.stderr, time.perf_counter() - started


def projection(path, expected, split):
    raw = path.read_bytes()
    if digest(raw) != expected:
        raise ValueError("projection hash mismatch")
    rows = [json.loads(line) for line in raw.splitlines()]
    keys = {"id", "p", "probes", "slots"} if split == "train" else {"id", "p", "probes"}
    if len(rows) != COUNTS[split] or len({row["id"] for row in rows}) != COUNTS[split]:
        raise ValueError("projection coverage mismatch")
    if any(set(row) != keys for row in rows):
        raise ValueError("unexpected projection fields")
    return raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("binary", "train", "dev", "test", "manifest", "output"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("revision")
    args = parser.parse_args()
    os.umask(0o077)
    args.output.mkdir(mode=0o700)
    binary = args.binary.resolve(strict=True)
    manifest = args.manifest.read_bytes()
    hashes = json.loads(manifest)["files"]
    train = projection(args.train, hashes["train.jsonl"], "train")
    packed, stderr, elapsed = invoke(binary, ["fit"], train)
    if stderr:
        raise RuntimeError(f"fit logged unexpected stderr: {stderr[:1000]!r}")
    weights = args.output / "weights.json"
    save(weights, packed)
    rows = json.loads(packed)["fits"]
    if (len(rows) != 9 or {(row["seed"], row["objective"]) for row in rows}
            != {(seed, objective) for seed in (11, 23, 47) for objective in MODES}):
        raise ValueError("missing registered fit")
    if any(row["updates"] != 528 or len(row["network"]) != 2330 for row in rows):
        raise ValueError("fit budget or architecture changed")
    output, clocks, times = [], [], {}
    for split in ("dev", "test"):
        public = projection(getattr(args, split), hashes[f"{split}.jsonl"], split)
        predictions, timing, times[split] = invoke(binary, ["predict", split, "/weights"], public, weights)
        pred_rows = [json.loads(line) for line in predictions.splitlines()]
        samples = [json.loads(line) for line in timing.splitlines()]
        if len(samples) != len(pred_rows) or len(pred_rows) != PREDICTIONS_PER_CASE * COUNTS[split]:
            raise ValueError("incomplete prediction and timing coverage")
        for sample, row in zip(samples, pred_rows, strict=True):
            if any(row[key] != sample[key] for key in ("id", "arm", "seed", "passes")):
                raise ValueError("timing identity mismatch")
        output.append(predictions)
        clocks.append(timing)
    predictions = b"".join(output)
    timing = b"".join(clocks)
    save(args.output / "predictions.jsonl", predictions)
    save(args.output / "timing.jsonl", timing)
    timer_summary = [json.loads(line)["elapsed_ns"] for line in timing.splitlines()]
    if any(type(ns) is not int or ns < 0 or ns > DEADLINE_NS for ns in timer_summary):
        raise ValueError("at least one patch missed the preregistered proposal deadline")
    summary = {
        "schema": "violet/x18-edit-run/v1",
        "revision": args.revision,
        "protocol_sha256": digest(Path(__file__).with_name("protocol.md").read_bytes()),
        "binary_sha256": digest(binary.read_bytes()),
        "manifest_sha256": digest(manifest),
        "weights_sha256": digest(packed),
        "predictions_sha256": digest(predictions),
        "timing_sha256": digest(timing),
        "fit_seconds": elapsed,
        "prediction_seconds": times,
        "max_proposal_ns": max(timer_summary),
        "prediction_rows": len(timer_summary),
        "hidden_feedback_calls": 0,
    }
    save(args.output / "receipt.json", (json.dumps(summary, indent=2) + "\n").encode())
    print(json.dumps(summary))


if __name__ == "__main__":
    main()
