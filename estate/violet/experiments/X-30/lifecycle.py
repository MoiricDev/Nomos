#!/usr/bin/env python3
"""Run one bounded study attempt and retire only scratch owned by that attempt."""

import argparse
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile


BUDGET_SECONDS = 12 * 3600
MIN_FREE_BYTES = 6 * 1024**3
IDENTIFIER = re.compile(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,95}")
TERMINAL_RECEIPTS = {"passed", "failed", "interrupted", "launch_failed", "error"}


def private_directory(path):
    metadata = path.lstat()
    if (not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != os.getuid()
            or metadata.st_mode & 0o077 or path.resolve() != path):
        raise ValueError(f"expected an owned private directory without symlinks: {path}")


def directory(path):
    path.mkdir(mode=0o700, exist_ok=True)
    private_directory(path)
    return path


def sync_directory(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def save_new(path, value):
    temporary = path.with_suffix(".pending")
    with temporary.open("x", encoding="utf-8") as output:
        json.dump(value, output, indent=2, sort_keys=True, allow_nan=False)
        output.write("\n")
        output.flush()
        os.fsync(output.fileno())
    os.link(temporary, path)
    temporary.unlink()
    sync_directory(path.parent)


def digest_file(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(descriptor, "rb") as source:
        metadata = os.fstat(source.fileno())
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_uid != os.getuid():
            raise ValueError(f"expected an owned regular artifact: {path}")
        digest = hashlib.file_digest(source, "sha256").hexdigest()
        os.fsync(descriptor)
        return {"bytes": metadata.st_size, "sha256": digest}


def tree_receipt(base):
    private_directory(base)
    files = {}
    for child in sorted(base.iterdir()):
        if child.is_dir() and not child.is_symlink():
            files.update({f"{child.name}/{name}": row for name, row in tree_receipt(child).items()})
        else:
            files[child.name] = digest_file(child)
    return files


def read_record(path):
    if path.is_symlink() or not path.is_file() or path.stat().st_uid != os.getuid():
        raise ValueError(f"untrusted manifest: {path}")
    return json.loads(path.read_bytes())


def verify_files(attempt, files):
    for name, expected in files.items():
        relative = Path(name)
        item = attempt / relative
        if (relative.is_absolute() or ".." in relative.parts or not relative.parts
                or item.parent.resolve() != item.parent or digest_file(item) != expected):
            raise ValueError(f"artifact disagrees with the closed manifest: {name}")


def archive(root, attempt, worker, command_exit):
    attempt_id = attempt.name
    launch = read_record(attempt / "launch.json")
    if launch["scratch"] != f"scratch/{attempt_id}":
        raise ValueError("scratch is outside the attempt manifest")
    archived = {"launch.json": digest_file(attempt / "launch.json")}
    if worker is not None:
        archived["worker.json"] = digest_file(attempt / "worker.json")
    for name in ("stdout.log", "stderr.log"):
        archived[name] = digest_file(attempt / name)
    evidence = tree_receipt(attempt / "evidence")
    elapsed = None if worker is None else worker.get("elapsed_seconds")
    charged = launch["reserved_seconds"]
    if type(elapsed) in (float, int) and math.isfinite(elapsed) and elapsed >= 0:
        charged = math.ceil(elapsed)
    result = {
        "attempt": attempt_id,
        "status": "launch_failed" if worker is None else worker["status"],
        "command_exit": command_exit,
        "charged_seconds": charged,
        "files": archived | {f"evidence/{name}": row for name, row in evidence.items()},
    }
    save_new(attempt / "terminal.json", result)
    retire(root, attempt)


def retire(root, attempt):
    terminal = read_record(attempt / "terminal.json")
    launch = read_record(attempt / "launch.json")
    if terminal["attempt"] != attempt.name or launch["scratch"] != f"scratch/{attempt.name}":
        raise ValueError("attempt manifest does not match the scratch directory")
    scratch = root / launch["scratch"]
    trash = root / "trash" / attempt.name
    if not scratch.exists() and not scratch.is_symlink():
        return
    verify_files(attempt, terminal["files"])
    private_directory(scratch)
    if trash.exists() or trash.is_symlink():
        raise ValueError(f"trash already contains {attempt.name}")
    scratch.rename(trash)
    sync_directory(scratch.parent)
    sync_directory(trash.parent)


def reconcile(root):
    spent = 0
    for attempt in sorted((root / "attempts").iterdir()):
        private_directory(attempt)
        if not IDENTIFIER.fullmatch(attempt.name):
            raise ValueError(f"invalid attempt directory: {attempt}")
        terminal_path = attempt / "terminal.json"
        if not terminal_path.is_file():
            worker_file = attempt / "worker.json"
            if worker_file.is_file():
                worker = read_record(worker_file)
                if worker["status"] in TERMINAL_RECEIPTS:
                    archive(root, attempt, worker, worker.get("worker_exit"))
            if not terminal_path.is_file():
                # An interrupted launcher can leave an active or ambiguous attempt.
                # Keep that scratch and reserve its full budget.
                spent += read_record(attempt / "launch.json")["reserved_seconds"]
                continue
        retire(root, attempt)
        spent += read_record(terminal_path)["charged_seconds"]
    return spent


def run(root, attempt_id, requested_seconds, command, *, gpu_build_receipt=None):
    if not IDENTIFIER.fullmatch(attempt_id) or not command or requested_seconds < 1:
        raise ValueError("valid attempt ID, positive time limit and command required")
    repo = Path.cwd()
    worker = repo / "workflow" / ("run-gpu" if gpu_build_receipt else "run-cpu")
    if not worker.is_file():
        raise ValueError("run the launcher from a Violet checkout")
    worker_source = worker.resolve(strict=True) if gpu_build_receipt else worker
    if gpu_build_receipt and worker_source != repo / "workflow/run-cpu":
        raise ValueError("the reviewed GPU entry point must resolve to the shared Violet worker")
    spent = reconcile(root)
    seconds = min(requested_seconds, BUDGET_SECONDS - spent - 5)
    if seconds < 1 or shutil.disk_usage(root).free < MIN_FREE_BYTES:
        raise ValueError("worker time or disk headroom exhausted")
    revision = subprocess.check_output(["jj", "log", "-r", "@", "--no-graph", "-T", "commit_id"],
                                       cwd=repo, text=True).strip()
    launch = {"revision": revision, "command": command, "scratch": f"scratch/{attempt_id}",
              "launcher": digest_file(Path(__file__).resolve())["sha256"],
              "worker": digest_file(worker_source)["sha256"], "reserved_seconds": seconds + 5}
    if gpu_build_receipt:
        profile = repo / "experiments/X-31/gpu/film.json"
        slot = command[-1]
        panel = "publisher" if slot == "mit" else "creator"
        if (root.name != "x31-runs" or gpu_build_receipt.resolve(strict=True) != profile
                or slot not in {"mit", "kurzgesagt", "3blue1brown", "veritasium"}
                or attempt_id != f"x31-{panel}-{slot}-vision-01"):
            raise ValueError("bounded GPU phases require the reviewed X-31 film profile")
        launch["gpu_profile_sha256"] = digest_file(profile)["sha256"]
    attempt = root / "attempts" / attempt_id
    if attempt.exists() or attempt.is_symlink():
        raise FileExistsError(f"attempt already exists: {attempt_id}")
    with tempfile.TemporaryDirectory(prefix=".launch-", dir=root) as staging:
        prepared = directory(Path(staging) / "attempt")
        directory(prepared / "evidence")
        save_new(prepared / "launch.json", launch)
        prepared.rename(attempt)
        sync_directory(attempt.parent)
    scratch = directory(root / "scratch" / attempt_id)
    evidence = attempt / "evidence"
    receipt_path = str(attempt / "worker.json")
    if gpu_build_receipt:
        argv = ["/usr/bin/timeout", "--signal=INT", "--kill-after=20", str(seconds), str(worker),
                "--receipt", receipt_path, "--build-receipt", str(profile), "--", *command]
    else:
        argv = [str(worker), "--physical-cores", "4", "--receipt", receipt_path,
                "--", "/usr/bin/env", f"VIOLET_X30_ARTIFACTS={evidence}",
                f"VIOLET_X30_SCRATCH={scratch}", f"TMPDIR={scratch}",
                "/usr/bin/timeout", "--kill-after=5", str(seconds), *command]
    with (attempt / "stdout.log").open("xb") as stdout, (attempt / "stderr.log").open("xb") as stderr:
        code = subprocess.run(argv, stdout=stdout, stderr=stderr, check=False).returncode
    receipt = attempt / "worker.json"
    observed = read_record(receipt) if receipt.is_file() else None
    if observed is not None and observed["status"] not in TERMINAL_RECEIPTS:
        raise ValueError(f"worker did not reach a confirmed terminal state: {attempt_id}")
    archive(root, attempt, observed, code)
    print((attempt / "terminal.json").as_posix())
    return code


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gpu-build-receipt", type=Path, help="reviewed X-31 CUDA film profile")
    parser.add_argument("root", type=Path)
    parser.add_argument("attempt")
    parser.add_argument("seconds", type=int)
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    os.umask(0o077)
    root = args.root.absolute()
    private_directory(root)
    if (root.parent != Path("/data/violet") or root.name not in {"x30-runs", "x31-runs", "x32-runs"}
            or not os.path.ismount("/data")):
        raise ValueError("expected an X-30, X-31 or X-32 archive on the mounted /data volume")
    for name in ("attempts", "scratch", "trash"):
        directory(root / name)
    descriptor = os.open(root / "worker.lock", os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    with os.fdopen(descriptor, "r+b") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        command = args.command[1:] if args.command[:1] == ["--"] else args.command
        return run(root, args.attempt, args.seconds, command, gpu_build_receipt=args.gpu_build_receipt)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        sys.exit(f"Violet study lifecycle: {error}")
