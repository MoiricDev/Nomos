"""Dispatch code-only inference after sealing matched fits and record the artifact pins."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import time

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parents[2]


def digest(data):
    return sha256(data).hexdigest()


def invoke(binary, argv, raw, timeout, checkpoint=None):
    command = [
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
        "--ro-bind", "/usr", "/usr", "--symlink", "/usr/lib64", "/lib64",
        "--ro-bind", str(binary), "/entry",
    ]
    if checkpoint is not None:
        command.extend(("--ro-bind", str(checkpoint), "/fit"))
    command.extend(("--remount-ro", "/", "--chdir", "/", "--", "/entry", *argv))
    started = time.monotonic()
    done = subprocess.run(command, input=raw, capture_output=True, timeout=timeout, check=True)
    if done.stderr:
        raise RuntimeError("unexpected child stderr")
    return done.stdout, time.monotonic() - started


def write(path, data):
    with path.open("xb") as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    path.chmod(0o400)


def projection(raw, count, expected, inference):
    if digest(raw) != expected:
        raise ValueError("projection digest mismatch")
    rows = [json.loads(line) for line in raw.splitlines()]
    if len(rows) != count or len({row["id"] for row in rows}) != count:
        raise ValueError("projection row count or identity mismatch")
    if inference:
        return b"".join((json.dumps({key: row[key] for key in ("id", "source")},
                                    separators=(",", ":")) + "\n").encode() for row in rows)
    return raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("binary", "train", "dev", "held", "out", "pins"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    pins = json.loads(args.pins.read_bytes())
    binary = args.binary.resolve(strict=True)
    args.out.mkdir(mode=0o700)
    train = projection(args.train.read_bytes(), 768, pins["train"], inference=False)
    fit, fit_seconds = invoke(binary, ["fit"], train, 420)
    checkpoint = args.out / "fit.json"
    write(checkpoint, fit)
    stats = json.loads(fit)
    if {(row["arm"], row["seed"]) for row in stats} != {
            (arm, seed) for arm in ("paired", "reconstruct") for seed in (11, 23, 47)} or len(stats) != 6:
        raise ValueError("fit coverage")
    if not all(row["active_parameters"] == 3000 and row["examples"] == 768 and row["updates"] == 864 for row in stats):
        raise ValueError("fit parameters or steps changed")
    for row in stats:
        del row["network"]
    write(args.out / "fit-summary.json", (json.dumps(stats, sort_keys=True, indent=2) + "\n").encode())
    predictions, times, projection_hashes = [], {}, {}
    for split, source, count in (("dev", args.dev, 192), ("test", args.held, 576)):
        public = projection(source.read_bytes(), count, pins[split], inference=True)
        projection_hashes[split] = digest(public)
        output, times[split] = invoke(binary, ["infer", split, "/fit"], public, 15, checkpoint)
        if len(output.splitlines()) != count * 6:
            raise ValueError("inference row coverage")
        predictions.append(output)
    combined = b"".join(predictions)
    write(args.out / "predictions.jsonl", combined)
    source = subprocess.check_output(
        ["jj", "log", "--no-graph", "-r", "@-", "-T", "commit_id"], cwd=PROJECT, text=True, timeout=5,
    ).strip()
    summary = {
        "schema": "violet/x17-trace-attempt/v1", "source_revision": source,
        "inputs_sha256": pins, "inference_code_only_sha256": projection_hashes,
        "protocol_sha256": digest((HERE / "protocol.md").read_bytes()), "binary_sha256": digest(binary.read_bytes()),
        "fit_sha256": digest(fit), "predictions_sha256": digest(combined), "fit_worker_wall_seconds": fit_seconds,
        "inference_seconds": times, "prediction_rows": len(combined.splitlines()),
    }
    write(args.out / "receipt.json", (json.dumps(summary, indent=2) + "\n").encode())
    print(json.dumps(summary))


if __name__ == "__main__":
    main()
