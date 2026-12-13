"""Compare three read-only simulated admissions on a pinned public projection."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import time

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parents[1]


def digest(raw):
    return sha256(raw).hexdigest()


def readonly_command(executable, command):
    return [
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
        "--ro-bind", "/usr", "/usr", "--symlink", "/usr/lib64", "/lib64",
        "--ro-bind", str(executable), "/entry", "--remount-ro", "/",
        "--chdir", "/", "--", *command,
    ]


def new_file(path, data):
    with path.open("xb") as target:
        target.write(data)
        target.flush()
        os.fsync(target.fileno())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("public", "typed", "out"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--public-sha256", required=True)
    args = parser.parse_args()
    os.umask(0o077)
    protocol_file = HERE / "protocol.json"
    protocol_bytes = protocol_file.read_bytes()
    protocol = json.loads(protocol_bytes)
    raw = args.public.read_bytes()
    if len(raw) > 4_000_000 or digest(raw) != args.public_sha256:
        raise ValueError("public projection size or digest mismatch")
    row_count = protocol["cohort"]["expected_rows_per_arm"]
    if len(raw.splitlines()) != row_count:
        raise ValueError("public projection count mismatch")
    args.out.mkdir(mode=0o700)
    control = HERE / "scripted.py"
    typed = args.typed.resolve(strict=True)
    commands = {
        "sandbox_script": readonly_command(control, ["/usr/bin/python3", "-B", "-I", "-S", "/entry", "sandbox_script"]),
        "scoped_script": readonly_command(control, ["/usr/bin/python3", "-B", "-I", "-S", "/entry", "scoped_script"]),
        "typed": readonly_command(typed, ["/entry"]),
    }
    timings = {arm: [] for arm in protocol["arms"]}
    outputs = {}
    for rotation in range(len(protocol["arms"])):
        order = protocol["arms"][rotation:] + protocol["arms"][:rotation]
        for arm in order:
            started = time.monotonic_ns()
            proc = subprocess.run(commands[arm], input=raw, capture_output=True, timeout=10, check=True)
            timings[arm].append(time.monotonic_ns() - started)
            if proc.stderr or len(proc.stdout.splitlines()) != row_count or len(proc.stdout) > 100_000:
                raise ValueError("unexpected arm result shape")
            checksum = digest(proc.stdout)
            if rotation == 0:
                new_file(args.out / f"{arm}.jsonl", proc.stdout)
                outputs[arm] = checksum
            elif checksum != outputs[arm]:
                raise ValueError("deterministic replay drift")
    source = subprocess.check_output(
        ["jj", "log", "--no-graph", "-r", "@-", "-T", "commit_id"], cwd=PROJECT, text=True, timeout=5,
    ).strip()
    by_path = {f: digest((HERE/f).read_bytes()) for f in
               ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "src/main.rs", "scripted.py", "compare.py")}
    receipt = {
        "schema": "violet/x12-arm-receipt/v1",
        "source_revision": source,
        "protocol_sha256": digest(protocol_bytes),
        "public_sha256": args.public_sha256,
        "files_sha256": by_path,
        "typed_binary_sha256": digest(typed.read_bytes()),
        "candidate_process_wall_ns": timings,
        "cpu_affinity": sorted(os.sched_getaffinity(0)),
        "rows_per_arm": row_count,
        "identical_replays_per_arm": len(protocol["arms"]),
        "outputs_sha256": outputs,
    }
    new_file(args.out / "arm-receipt.json", (json.dumps(receipt, indent=2) + "\n").encode())
    print(json.dumps(dict(rows=row_count, outputs_sha256=outputs)))


if __name__ == "__main__":
    main()
