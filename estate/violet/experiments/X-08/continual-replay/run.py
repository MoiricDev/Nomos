"""Project MNIST once, isolate each update, then independently score sealed predictions."""

import argparse
from collections import Counter
import gzip
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import random
from statistics import mean
import struct
import subprocess
from time import monotonic_ns

HERE = Path(__file__).resolve().parent
ASSETS = HERE.parents[1] / "X-29/plasticity/local-learning/inputs.json"
FEATURES = 196
ROW = 201
PARAMETERS = 6634
WEIGHT_END = 18 + 4 * PARAMETERS
TEST = 10_000
SEEDS = (11, 29, 47, 67, 89)
POLICIES = ("current_only", "fifo", "reservoir", "balanced")
PHASES = range(1, 6)


def digest(data):
    return sha256(data).hexdigest()


def encoded(value):
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":")).encode() + b"\n"


def write(path, data):
    with path.open("xb") as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    path.chmod(0o400)
    return digest(data)


def checked(path, expected):
    data = path.read_bytes()
    if digest(data) != expected:
        raise ValueError(f"bytes differ from frozen evidence: {path.name}")
    return data


def pin_source(source):
    metadata = json.loads(ASSETS.read_text())
    pins = {Path(v["path"]).name: v["sha256"] for v in metadata["artifacts"]
            if v["path"].startswith("mnist/")}
    assert len(pins) == 4
    return {name: checked(source / name, identity) for name, identity in pins.items()}


def images(data, count):
    unpacked = gzip.decompress(data)
    assert struct.unpack(">IIII", unpacked[:16]) == (2051, count, 28, 28)
    assert len(unpacked) == 16 + count * 784
    return memoryview(unpacked)[16:]


def labels(data, count):
    unpacked = gzip.decompress(data)
    assert struct.unpack(">II", unpacked[:8]) == (2049, count)
    assert len(unpacked) == 8 + count and max(unpacked[8:]) <= 9
    return unpacked[8:]


def project(pixels):
    return bytes((pixels[i] + pixels[i + 1] + pixels[i + 28] + pixels[i + 29] + 2) // 4
                 for row in range(0, 784, 56) for i in range(row, row + 28, 2))


def draw_order(domain, value):
    return sha256(domain + value.to_bytes(4, "little")).digest()


def prepare(source, output):
    raw = pin_source(source)
    train_images = images(raw["train-images-idx3-ubyte.gz"], 60_000)
    train_labels = labels(raw["train-labels-idx1-ubyte.gz"], 60_000)
    test = images(raw["t10k-images-idx3-ubyte.gz"], TEST)
    selections = [sorted((i for i, value in enumerate(train_labels) if value == digit),
                         key=lambda index: draw_order(b"x08-select/", index))[:1024] for digit in range(10)]
    output.mkdir(mode=0o700)
    files = {}
    for phase in PHASES:
        ids = sorted(selections[2 * phase - 2] + selections[2 * phase - 1],
                     key=lambda index: draw_order(b"x08-stream/", index))
        data = b"".join(bytes([train_labels[index]]) + struct.pack("<I", index)
                        + project(train_images[index * 784:(index + 1) * 784]) for index in ids)
        filename = f"train-{phase}.bin"
        files[filename] = write(output / filename, data)
    files["test.bin"] = write(output / "test.bin", b"".join(
        project(test[start:start + 784]) for start in range(0, len(test), 784)))
    manifest = {"source": {name: digest(contents) for name, contents in raw.items()},
                "decoded_train_pixels": digest(train_images), "decoded_train_labels": digest(train_labels),
                "decoded_test_pixels": digest(test), "files": files}
    write(output / "manifest.json", encoded(manifest))


def invoke(binary, args, data, checkpoint=None):
    command = [
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
        "--ro-bind", "/usr", "/usr", "--symlink", "/usr/lib64", "/lib64",
        "--ro-bind", str(binary), "/entry",
    ]
    if checkpoint is not None:
        command.extend(("--ro-bind", str(checkpoint), "/previous"))
    command.extend(("--remount-ro", "/", "--chdir", "/", "--", "/entry", *args))
    start = monotonic_ns()
    result = subprocess.run(command, input=data, capture_output=True, timeout=30)
    return result, monotonic_ns() - start


def snapshot_name(policy, seed, phase):
    return f"{policy}-{seed}-{phase}"


def fit(binary, output, train, seed, phase, policy, parent):
    args = ["fit", str(seed), str(phase), str(POLICIES.index(policy))]
    process, elapsed = invoke(binary, args, train, parent)
    if process.returncode:
        raise RuntimeError(f"failed {policy}, {seed}, episode {phase}: {process.stderr[:500]!r}")
    receipt = json.loads(process.stderr)
    receipt["wall_ns"] = elapsed
    receipt["checkpoint_sha256"] = write(output, process.stdout)
    receipt["parent_sha256"] = digest(parent.read_bytes()) if parent else None
    return receipt


def predict(binary, test, checkpoint):
    run, elapsed = invoke(binary, ["predict"], test, checkpoint)
    if run.returncode or run.stderr or len(run.stdout) != TEST or max(run.stdout) >= 10:
        raise RuntimeError(f"held prediction structure failed, exit {run.returncode}: {run.stderr[:500]!r}")
    return run.stdout, elapsed


def run(projection, binary, output):
    manifest = (projection / "manifest.json").read_bytes()
    dataset = {name: checked(projection / name, identity)
               for name, identity in json.loads(manifest)["files"].items()}
    binary = binary.resolve(strict=True)
    binary_hash = digest(binary.read_bytes())
    output.mkdir(mode=0o700)
    checkpoints = output / "checkpoints"
    predictions = output / "predictions"
    checkpoints.mkdir()
    predictions.mkdir()
    receipts = {}
    # Freeze every update before the first test image is sent to the executable.
    for seed in SEEDS:
        for phase in PHASES:
            order = POLICIES[phase % len(POLICIES):] + POLICIES[:phase % len(POLICIES)]
            for policy in order:
                name = snapshot_name(policy, seed, phase)
                previous = checkpoints / snapshot_name(policy, seed, phase - 1) if phase > 1 else None
                receipts[name] = fit(binary, checkpoints / name, dataset[f"train-{phase}.bin"],
                                     seed, phase, policy, previous)
    for name, receipt in receipts.items():
        checkpoint = checkpoints / name
        checked(checkpoint, receipt["checkpoint_sha256"])
        output_bytes, clock = predict(binary, dataset["test.bin"], checkpoint)
        receipt["prediction_sha256"] = write(predictions / name, output_bytes)
        receipt["prediction_wall_ns"] = clock
    if digest(binary.read_bytes()) != binary_hash:
        raise RuntimeError("candidate binary changed during execution")
    write(output / "freeze.json", encoded({"binary_sha256": binary_hash,
          "projection_sha256": digest(manifest), "snapshots": receipts}))


def replay(projection, binary, original, output):
    output.mkdir(mode=0o700)
    binary = binary.resolve(strict=True)
    freeze = json.loads((original / "freeze.json").read_bytes())
    manifest = json.loads(checked(projection / "manifest.json", freeze["projection_sha256"]))
    data = {name: checked(projection / name, identity)
            for name, identity in manifest["files"].items()}
    checked(binary, freeze["binary_sha256"])
    receipts = {}
    for seed in SEEDS:
        for policy in POLICIES:
            restored = snapshot_name(policy, seed, 2)
            previous = original / "checkpoints" / restored
            checked(previous, freeze["snapshots"][restored]["checkpoint_sha256"])
            for phase in (3, 4, 5):
                name = snapshot_name(policy, seed, phase)
                copy = output / name
                receipt = fit(binary, copy, data[f"train-{phase}.bin"], seed, phase, policy, previous)
                expected = freeze["snapshots"][name]
                for field in ("checkpoint_sha256", "parent_sha256", "updates", "supplemental_draws"):
                    if receipt[field] != expected[field]:
                        raise ValueError(f"rollback replay mismatch for {name}, {field}")
                output_bytes, clock = predict(binary, data["test.bin"], copy)
                receipt["prediction_sha256"] = digest(output_bytes)
                receipt["prediction_wall_ns"] = clock
                if receipt["prediction_sha256"] != expected["prediction_sha256"]:
                    raise ValueError(f"restored predictions differ for {name}")
                receipts[name] = receipt
                if phase > 3:
                    previous.unlink()
                previous = copy
            previous.unlink()
    # A wrong parent must fail before any new state is written.
    wrong_parent = original / "checkpoints" / snapshot_name("current_only", SEEDS[0], 1)
    bad, _ = invoke(binary, ["fit", str(SEEDS[0]), "3", "0"], data["train-3.bin"], wrong_parent)
    assert bad.returncode and not bad.stdout and b"checkpoint lineage" in bad.stderr
    write(output / "rollback.json", encoded({"restored_episode": 2, "wrong_parent_exit": bad.returncode,
                                            "replayed": receipts}))


def records(data):
    assert len(data) % ROW == 0
    return {struct.unpack_from("<I", data, i + 1)[0]: data[i:i + ROW]
            for i in range(0, len(data), ROW)}


def checkpoint_extract(raw, seed, phase, policy):
    assert raw[:18] == b"VIOLET08" + struct.pack("<QBB", seed, phase, POLICIES.index(policy))
    weights = struct.unpack_from(f"<{PARAMETERS}f", raw, 18)
    assert all(math.isfinite(value) for value in weights)
    active = 0 if policy == "current_only" else 400
    assert len(raw) == WEIGHT_END + active * ROW
    memory = records(raw[WEIGHT_END:])
    assert len(memory) == active
    return weights, memory


def independent_prediction(weights, pixels):
    def linear(values, start, fan_in):
        return weights[start + fan_in] + sum(weights[start + i] * x for i, x in enumerate(values))
    values = [p / 255. for p in pixels]
    hidden = [max(0., linear(values, i * 197, 196)) for i in range(32)]
    logits = [linear(hidden, 32 * 197 + i * 33, 32) for i in range(10)]
    return max(range(10), key=logits.__getitem__)


def accuracy(prediction, test_labels, counts):
    right = Counter(truth for actual, truth in zip(prediction, test_labels, strict=True) if actual == truth)
    return [right[k] / counts[k] for k in range(10)]


def metrics(curve):
    final = curve[-1]
    old = mean(final[:8])
    old_at_acquisition = mean(curve[phase][j] for phase in range(4) for j in (2 * phase, 2 * phase + 1))
    return {"final": mean(final), "old_at_end": old, "latest_at_end": mean(final[8:]),
            "mean_drop_from_acquisition": old_at_acquisition - old,
            "seen_after_each_episode": [mean(row[:2 * phase]) for phase, row in zip(PHASES, curve)]}


def grade(source, projection, original, rollback, target):
    freeze = json.loads((original / "freeze.json").read_bytes())
    saved = freeze["snapshots"]
    jobs = {snapshot_name(policy, seed, phase) for seed in SEEDS for phase in PHASES for policy in POLICIES}
    assert set(saved) == jobs
    rolled = json.loads((rollback / "rollback.json").read_bytes())
    assert rolled["restored_episode"] == 2 and rolled["wrong_parent_exit"] != 0
    assert set(rolled["replayed"]) == {name for name in jobs if name[-1] in "345"}
    for name, receipt in rolled["replayed"].items():
        for field in ("checkpoint_sha256", "parent_sha256", "prediction_sha256", "updates", "supplemental_draws"):
            assert receipt[field] == saved[name][field]
    pin = json.loads(checked(projection / "manifest.json", freeze["projection_sha256"]))
    raw = pin_source(source)
    assert pin["source"] == {name: digest(data) for name, data in raw.items()}
    truth = labels(raw["t10k-labels-idx1-ubyte.gz"], TEST)
    test = checked(projection / "test.bin", pin["files"]["test.bin"])
    record_sets = {phase: records(checked(projection / f"train-{phase}.bin",
                                 pin["files"][f"train-{phase}.bin"])) for phase in PHASES}
    assert all(len(items) == 2048 for items in record_sets.values())
    assert len(set.union(*(set(rows) for rows in record_sets.values()))) == 10_240
    counts = Counter(truth)
    detail = {}
    subsets = [73, 375, 1734, 2029, 4137, 6125, 7846, 9002]
    for seed in SEEDS:
        seed_metrics = detail[str(seed)] = {}
        initial = {}
        for policy in POLICIES:
            scores, buffer_sizes, parents = [], [], None
            previous = {}
            for phase in PHASES:
                name = snapshot_name(policy, seed, phase)
                receipt = saved[name]
                state = checked(original / "checkpoints" / name, receipt["checkpoint_sha256"])
                weights, memory = checkpoint_extract(state, seed, phase, policy)
                entries = record_sets[phase]
                incoming = entries | previous
                assert all(incoming.get(idx) == item for idx, item in memory.items())
                if policy == "fifo":
                    assert list(memory) == list(entries)[-400:]
                if policy == "balanced":
                    size = 2 * phase
                    assert Counter(row[0] for row in memory.values()) == {
                        k: 400 // size + (k < 400 % size) for k in range(size)}
                draws = receipt["supplemental_draws"]
                assert receipt["parent_sha256"] == parents and receipt["updates"] == 128
                assert len(draws) == 10 and sum(draws) == 4096
                allowed = {row[0] for row in (previous or entries).values()}
                assert {index for index, count in enumerate(draws) if count} <= allowed
                parents, previous = receipt["checkpoint_sha256"], memory
                prediction = checked(original / "predictions" / name, receipt["prediction_sha256"])
                assert len(prediction) == TEST and max(prediction) < 10
                for index in subsets:
                    assert independent_prediction(weights, test[index * FEATURES:(index + 1) * FEATURES]) == prediction[index]
                if phase == 1:
                    initial[policy] = state[18:WEIGHT_END], prediction
                scores.append(accuracy(prediction, truth, counts))
                buffer_sizes.append(dict(Counter(row[0] for row in memory.values())))
            seed_metrics[policy] = {"accuracy_by_digit": scores, "retained_by_digit": buffer_sizes, **metrics(scores)}
        baseline = initial["current_only"]
        assert all(first == baseline for first in initial.values())
        fixed = seed_metrics["current_only"]["accuracy_by_digit"][0]
        seed_metrics["frozen"] = {"accuracy_by_digit": [fixed] * 5, **metrics([fixed] * 5)}
    summary = {policy: {field: mean(scores[policy][field] for scores in detail.values())
                       for field in ("final", "old_at_end", "latest_at_end", "mean_drop_from_acquisition")}
               for policy in (*POLICIES, "frozen")}
    gate = {}
    for name in ("reservoir", "balanced"):
        gate[name] = {
            seed: {
                "retention_within_ten_points": arms[name]["mean_drop_from_acquisition"] <= .10,
                "old_five_points_over_fifo": arms[name]["old_at_end"] >= arms["fifo"]["old_at_end"] + .05,
                "new_twenty_points_over_frozen": arms[name]["latest_at_end"] >= arms["frozen"]["latest_at_end"] + .20,
                "new_eighty_percent": arms[name]["latest_at_end"] >= .80,
            }
            for seed, arms in detail.items()
        }
    paired = [arms["balanced"]["old_at_end"] - arms["reservoir"]["old_at_end"] for arms in detail.values()]
    rng = random.Random(89)
    resampled = sorted(mean(rng.choices(paired, k=len(paired))) for _ in range(10_000))
    write(target, encoded({
        "schema": "violet-x08-continual-replay-v1", "summary": summary, "seeds": detail,
        "gate": gate, "promoted_on_panel": {name: all(all(v.values()) for v in tests.values()) for name, tests in gate.items()},
        "balanced_minus_reservoir_old": {"paired": paired, "mean": mean(paired),
                                        "resample_95": [resampled[249], resampled[9749]],
                                        "practical_gate": mean(paired) >= .02 and resampled[249] > 0},
        "snapshots": len(jobs), "predictions": len(jobs) * TEST, "independent_model_readbacks": len(jobs) * len(subsets),
        "rollbacks": len(rolled["replayed"]), "rollback_disallowed_parent": rolled["wrong_parent_exit"],
        "inputs": pin, "snapshot_freeze_sha256": digest((original / "freeze.json").read_bytes()),
        "rollback_sha256": digest((rollback / "rollback.json").read_bytes()), "grading_code_sha256": digest(Path(__file__).read_bytes()),
        "decoded_held_labels_sha256": digest(truth),
    }))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", choices=("prepare", "run", "replay", "grade"))
    parser.add_argument("paths", nargs="+", type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    {"prepare": prepare, "run": run, "replay": replay, "grade": grade}[args.step](*args.paths)


if __name__ == "__main__":
    main()
