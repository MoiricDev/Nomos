"""Fit X-20 on training data and freeze separate sandboxed prediction streams."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

COUNTS = {"train": 640, "dev": 128, "test": 384}
PER_CASE = (15 * 3 + 1) * 3


def digest(data):
    return hashlib.sha256(data).hexdigest()


def write(path, data):
    with path.open("xb") as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    path.chmod(0o400)


def invoke(binary, args, projection, checkpoint=None):
    command = [
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
        "--ro-bind", "/usr", "/usr", "--symlink", "/usr/lib64", "/lib64",
        "--ro-bind", str(binary), "/entry",
    ]
    if checkpoint is not None:
        command.extend(("--ro-bind", str(checkpoint), "/fits"))
    command.extend(("--remount-ro", "/", "--chdir", "/", "--", "/entry", *args))
    start = time.perf_counter()
    result = subprocess.run(command, input=projection, capture_output=True, timeout=100)
    if result.returncode or result.stderr:
        raise RuntimeError(f"sandbox failed ({result.returncode}): {result.stderr[:1000]!r}")
    return result.stdout, time.perf_counter() - start


def load(path, expected, split):
    raw = path.read_bytes()
    if digest(raw) != expected:
        raise ValueError("projection hash mismatch")
    rows = [json.loads(line) for line in raw.splitlines()]
    if len(rows) != COUNTS[split] or len({row["id"] for row in rows}) != COUNTS[split]:
        raise ValueError("projection coverage mismatch")
    keys = {"id", "graph", "cost"} if split == "train" else {"id", "graph"}
    if any(set(row) != keys for row in rows):
        raise ValueError(f"unexpected fields in {split} projection")
    return raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("binary", "train", "dev", "test", "manifest", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("revision")
    args = parser.parse_args()
    os.umask(0o077)
    args.output.mkdir(mode=0o700)
    manifest = args.manifest.read_bytes()
    expected = json.loads(manifest)["files"]
    binary = args.binary.resolve(strict=True)
    train = load(args.train, expected["train.jsonl"], "train")
    packed, fit_seconds = invoke(binary, ["fit"], train)
    fits = args.output / "fits.json"
    write(fits, packed)
    rows = json.loads(packed)
    fit_keys = {(row["seed"], row["trace"], json.dumps(row["mode"], sort_keys=True)) for row in rows}
    if len(rows) != 30 or len(fit_keys) != 30 or any(row["updates"] != 600 for row in rows):
        raise ValueError("missing paired fits or changed optimizer budget")
    times, streams = {}, []
    for split in ("dev", "test"):
        inputs = load(getattr(args, split), expected[f"{split}.jsonl"], split)
        output, times[split] = invoke(binary, ["predict", split, "/fits"], inputs, fits)
        if len(output.splitlines()) != COUNTS[split] * PER_CASE:
            raise ValueError("prediction row count changed")
        streams.append(output)
    combined = b"".join(streams)
    write(args.output / "predictions.jsonl", combined)
    summary = {
        "schema": "violet/x20-feedback-run/v1",
        "revision": args.revision,
        "protocol_sha256": digest(Path(__file__).with_name("protocol.md").read_bytes()),
        "binary_sha256": digest(binary.read_bytes()),
        "manifest_sha256": digest(manifest),
        "fit_sha256": digest(packed),
        "predictions_sha256": digest(combined),
        "fit_seconds": fit_seconds,
        "prediction_seconds": times,
        "prediction_rows": len(combined.splitlines()),
        "fit_runs": len(rows),
        "fit_edge_visits": rows[0]["fit_edge_visits"],
    }
    write(args.output / "receipt.json", (json.dumps(summary, indent=2) + "\n").encode())
    print(json.dumps(summary))


if __name__ == "__main__":
    main()
