"""Fit the bounded codec and encode held coordinates in isolated processes."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import time

MIN = (0, -3, -20, -3, -3, -4, -1, -5, 0, 0)
MAX = (3, 3, 20, 3, 3, 4, 1, 5, 1, 1)
BLOCKS = ((2,), (0, 1, 8), (3, 4), (5, 9), (6, 7))
GUARD = (0, 1, 2, 8)
COUNTS = {"train": 768, "dev": 192, "test": 720}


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
        command.extend(("--ro-bind", str(checkpoint), "/tables"))
    command.extend(("--remount-ro", "/", "--chdir", "/", "--", "/entry", *args))
    start = time.perf_counter()
    result = subprocess.run(command, input=projection, capture_output=True, timeout=15)
    if result.returncode or result.stderr:
        raise RuntimeError(f"sandbox failed ({result.returncode}): {result.stderr[:1000]!r}")
    return result.stdout, time.perf_counter() - start


def projection(path, expected, count):
    raw = path.read_bytes()
    if digest(raw) != expected:
        raise ValueError("projection hash mismatch")
    rows = [json.loads(line) for line in raw.splitlines()]
    if len(rows) != count or len({row["id"] for row in rows}) != count:
        raise ValueError("projection coverage mismatch")
    for row in rows:
        if set(row) != {"id", "v"} or len(row["v"]) != 10:
            raise ValueError("non-coordinate data in projection")
    return raw


def round_away(value):
    fraction, whole = math.modf(value)
    if abs(fraction) >= 0.5:
        whole += math.copysign(1, fraction)
    return int(whole)


def reconstruct(arm, bits, seed, code, runs):
    if arm == "lossless":
        [packed] = code
        decoded = []
        for lo, hi in reversed(list(zip(MIN, MAX))):
            packed, digit = divmod(packed, hi - lo + 1)
            decoded.append(lo + digit)
        if packed:
            raise ValueError("lossless code overflow")
        return decoded[::-1]
    protected = arm in {"guard_protected", "guard_joint"}
    width = (bits - 12) // 6 if protected else bits // 10
    run = runs[seed, width]
    tables = run["fitted_joint" if arm in {"joint_fit", "guard_joint"} else "greedy"]
    result = [None] * 10
    if protected:
        for i, q in zip(GUARD, code[:4]):
            result[i] = MIN[i] + q
        code, tables, blocks = code[4:], tables[2:], BLOCKS[2:]
    else:
        blocks = BLOCKS
    for block, table, a, b in zip(blocks, tables, code[::2], code[1::2], strict=True):
        for j, i in enumerate(block):
            summed = table["coarse"][a][j] + table["fine"][b][j]
            value = MIN[i] + round_away(summed * (MAX[i] - MIN[i]))
            result[i] = max(MIN[i], min(MAX[i], value))
    return result


def run(args):
    output = args.output
    output.mkdir(mode=0o700)
    source = Path(__file__).resolve().parent
    files = json.loads(args.manifest.read_bytes())["files"]
    binary = args.binary.resolve(strict=True)
    train = projection(args.train, files["train.jsonl"], COUNTS["train"])
    tables, fit_seconds = invoke(binary, ["fit"], train)
    fit = output / "tables.json"
    write(fit, tables)
    rows = json.loads(tables)
    runs = {(row["seed"], row["width"]): row for row in rows}
    if len(rows) != 6 or set(runs) != {(s, w) for s in (11, 23, 47) for w in (2, 3)}:
        raise ValueError("missing fitted codebooks")
    predictions = []
    times = {}
    for split in ("dev", "test"):
        public = projection(getattr(args, split), files[f"{split}.jsonl"], COUNTS[split])
        frozen, times[split] = invoke(binary, ["encode", split, "/tables"], public, fit)
        predictions.append(frozen)
    combined = b"".join(predictions)
    write(output / "predictions.jsonl", combined)
    summary = {
        "schema": "violet/x19-codec-run/v1",
        "revision": args.revision,
        "protocol_sha256": digest((source / "protocol.md").read_bytes()),
        "binary_sha256": digest(binary.read_bytes()),
        "tables_sha256": digest(tables),
        "predictions_sha256": digest(combined),
        "manifest_sha256": digest(args.manifest.read_bytes()),
        "fit_seconds": fit_seconds,
        "projection_seconds": times,
        "rows": len(combined.splitlines()),
    }
    write(output / "receipt.json", (json.dumps(summary, indent=2) + "\n").encode())
    print(json.dumps(summary))


def verify(tables, predictions):
    rows = json.loads(tables.read_bytes())
    runs = {(r["seed"], r["width"]): r for r in rows}
    records = [json.loads(line) for line in predictions.read_bytes().splitlines()]
    if len(records) != (COUNTS["dev"] + COUNTS["test"]) * 31:
        raise ValueError("incomplete prediction rows")
    for row in records:
        reconstructed = reconstruct(row["arm"], row["bits"], row["seed"], row["code"], runs)
        if reconstructed != row["decoded"]:
            raise ValueError(f"codebook replay differed on {row['id']} {row['arm']}")
    print(f"Reconstructed all {len(records)} coordinate rows from codes and frozen tables alone.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    encode = actions.add_parser("run")
    for name in ("binary", "train", "dev", "test", "manifest", "output"):
        encode.add_argument(name, type=Path)
    encode.add_argument("revision")
    check = actions.add_parser("verify")
    check.add_argument("tables", type=Path)
    check.add_argument("predictions", type=Path)
    args = parser.parse_args()
    if args.action == "run":
        run(args)
    else:
        verify(args.tables, args.predictions)


if __name__ == "__main__":
    main()
