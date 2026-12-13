"""Check a fixed frequency-only adjustment on sealed final checkpoints."""

import argparse
from collections import Counter
import json
import math
import os
from pathlib import Path
from statistics import mean
import struct
from tempfile import TemporaryDirectory

from run import SEEDS, TEST, WEIGHT_END, accuracy, checked, digest, encoded, labels, pin_source, predict, write

POLICIES = ("reservoir", "balanced")


def run(projection, original, binary, output):
    original_freeze = (original / "freeze.json").read_bytes()
    freeze = json.loads(original_freeze)
    manifest = json.loads(checked(projection / "manifest.json", freeze["projection_sha256"]))
    pictures = checked(projection / "test.bin", manifest["files"]["test.bin"])
    binary = binary.resolve(strict=True)
    checked(binary, freeze["binary_sha256"])
    output.mkdir(mode=0o700)
    rows = {}
    with TemporaryDirectory(dir=output) as scratch:
        for seed in SEEDS:
            for policy in POLICIES:
                name = f"{policy}-{seed}-5"
                receipt = freeze["snapshots"][name]
                parent = original / "checkpoints" / name
                raw = checked(parent, receipt["checkpoint_sha256"])
                before, unchanged_sandbox_ns = predict(binary, pictures, parent)
                assert digest(before) == receipt["prediction_sha256"]
                counts = [count + (2048 if digit >= 8 else 0)
                          for digit, count in enumerate(receipt["supplemental_draws"])]
                assert sum(counts) == 8192 and min(counts) > 0
                adjusted = bytearray(raw)
                offsets = [WEIGHT_END - 4 - (9 - digit) * 33 * 4 for digit in range(10)]
                for count, offset in zip(counts, offsets, strict=True):
                    bias, = struct.unpack_from("<f", raw, offset)
                    struct.pack_into("<f", adjusted, offset, bias - math.log(count / 8192))
                allowed = {byte for offset in offsets for byte in range(offset, offset + 4)}
                assert all(a == b or i in allowed for i, (a, b) in enumerate(zip(raw, adjusted, strict=True)))
                derived = Path(scratch) / name
                state_hash = write(derived, adjusted)
                after, adjusted_sandbox_ns = predict(binary, pictures, derived)
                rows[name] = {
                    "counts": counts, "derived_sha256": state_hash, "raw_prediction_sha256": digest(before),
                    "adjusted_prediction_sha256": write(output / name, after),
                    "unchanged_sandbox_ns": unchanged_sandbox_ns, "adjusted_sandbox_ns": adjusted_sandbox_ns,
                }
    write(output / "freeze.json", encoded({"original_freeze_sha256": digest(original_freeze), "rows": rows}))


def score(source, original, output, target):
    frozen = (output / "freeze.json").read_bytes()
    experiment = json.loads(frozen)
    manifest = json.loads(checked(original / "freeze.json", experiment["original_freeze_sha256"]))
    truth = labels(pin_source(source)["t10k-labels-idx1-ubyte.gz"], TEST)
    counts = Counter(truth)
    assert set(experiment["rows"]) == {f"{p}-{s}-5" for p in POLICIES for s in SEEDS}
    scores = {}
    for name, row in experiment["rows"].items():
        assert manifest["snapshots"][name]["prediction_sha256"] == row["raw_prediction_sha256"]
        raw = checked(original / "predictions" / name, row["raw_prediction_sha256"])
        adjusted = checked(output / name, row["adjusted_prediction_sha256"])
        values = {}
        for version, prediction in (("raw", raw), ("adjusted", adjusted)):
            per_class = accuracy(prediction, truth, counts)
            wrong = sum(y < 8 and p != y for y, p in zip(truth, prediction, strict=True))
            sent_to_new = sum(y < 8 and p >= 8 for y, p in zip(truth, prediction, strict=True))
            values[version] = {
                "old": mean(per_class[:8]), "new": mean(per_class[8:]), "all": mean(per_class),
                "old_errors": wrong, "old_errors_sent_to_new": sent_to_new,
            }
        scores[name] = values
    summary = {
        policy: {version: {field: mean(arms[version][field] for name, arms in scores.items() if name.startswith(policy))
                           for field in ("old", "new", "all")}
                 for version in ("raw", "adjusted")}
        for policy in POLICIES
    }
    write(target, encoded({"scores": scores, "summary": summary,
                           "prediction_freeze_sha256": digest(frozen),
                           "source_sha256": digest(Path(__file__).read_bytes())}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("run", "score"))
    parser.add_argument("paths", nargs=4, type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    (run if args.stage == "run" else score)(*args.paths)


if __name__ == "__main__":
    main()
