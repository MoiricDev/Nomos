#!/usr/bin/env python3
"""Bind the prepared adapter and run its single bounded hosted block."""
from datetime import datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

ARCHIVE = Path("/data/violet/public-models/capability-atlas-01/provider")
LANE = Path("experiments/capability-atlas/provider")


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def write(name, data, mode=0o400):
    path = ARCHIVE / name
    with path.open("xb") as file:
        file.write(data)
    path.chmod(mode)
    return path


def write_json(name, value):
    return write(name, (json.dumps(value, indent=2, sort_keys=True) + "\n").encode())


def now():
    return datetime.now(timezone.utc).isoformat()


def main():
    wrapper_revision, receipt_name = sys.argv[1:]
    wrapper = subprocess.check_output(["git", "show", f"{wrapper_revision}:{LANE}/launch.py"])
    if wrapper != Path(__file__).read_bytes():
        raise ValueError("launch wrapper differs from frozen source")
    if Path(receipt_name).name != receipt_name:
        raise ValueError("build receipt must be in the hosted archive")
    build_receipt = ARCHIVE / receipt_name
    build = json.loads(build_receipt.read_bytes())
    if build["status"] != "passed":
        raise ValueError("build receipt is not terminal and successful")
    staged = json.loads((ARCHIVE / "staged-adapter.json").read_bytes())
    projection = ARCHIVE / "public-xsum.jsonl"
    protocol = ARCHIVE / "protocol.md"
    source = ARCHIVE / "source.tar"
    adapted = ARCHIVE / "source/experiments/composite/providers/src/xsum.rs"
    if digest(source) != staged["source_archive_sha256"] or digest(adapted) != staged["adapted_xsum_sha256"]:
        raise ValueError("staged adapter provenance mismatch")
    cli = Path(shutil.which("codex")).resolve(strict=True)
    binary = write("violet-composite-providers", (ARCHIVE / "build/release/violet-composite-providers").read_bytes(),
                   0o500)
    behavior_bytes = subprocess.check_output([str(binary), "luna-xsum-behavior"])
    behavior = json.loads(behavior_bytes)
    if (behavior["cases"], behavior["attempts_per_id"], behavior["concurrency"],
            behavior["model"], behavior["effort"]) != (8, 1, 4, "gpt-6-luna", "low"):
        raise ValueError("unexpected hosted budget or model selector")
    if (digest(projection) != behavior["public_projection_sha256"]
            or digest(protocol) != behavior["protocol_sha256"]
            or staged["source_revision"] != behavior["protocol_revision"]):
        raise ValueError("projection or frozen protocol differs from adapter contract")
    subprocess.run([str(binary), "luna-xsum-validate", str(projection)], check=True)
    with TemporaryDirectory(dir=ARCHIVE, prefix="projection-check-") as directory:
        altered = Path(directory) / "altered.jsonl"
        altered.write_bytes(projection.read_bytes() + b"\n")
        rejection = subprocess.run([str(binary), "luna-xsum-validate", str(altered)], capture_output=True)
        if rejection.returncode != 1 or rejection.stderr != b"violet provider: xsum_projection_digest_mismatch\n":
            raise ValueError("altered projection was not rejected")
    cli_version = subprocess.check_output([str(cli), "--version"]).decode().strip()
    if cli_version != "codex-cli " + behavior["isolation"]["codex_cli_version"]:
        raise ValueError("CLI version drift")

    argv = [str(binary), "luna-xsum", str(projection)]
    launch = write_json("launch.json", {
        "schema": "violet/atlas-luna-xsum-launch/v1", "argv": argv,
        "wrapper_revision": wrapper_revision, "wrapper_sha256": sha256(wrapper).hexdigest(),
        "source_revision": staged["source_revision"], "source_archive_sha256": digest(source),
        "adapted_xsum_sha256": digest(adapted), "build_receipt": receipt_name,
        "build_receipt_sha256": digest(build_receipt),
        "binary_sha256": digest(binary), "behavior_sha256": sha256(behavior_bytes).hexdigest(),
        "cli_version": cli_version, "cli_path": str(cli), "cli_binary_sha256": digest(cli),
        "protocol_revision": behavior["protocol_revision"], "protocol_sha256": digest(protocol),
        "public_projection_sha256": digest(projection),
        "controls": {"pinned_projection": "accepted", "altered_projection": "rejected"},
    })
    write_json("hosted-start.json", {"started_at": now(), "launch_sha256": digest(launch)})
    with (ARCHIVE / "hosted.stdout").open("xb") as stdout, (ARCHIVE / "hosted.stderr").open("xb") as stderr:
        started = time.monotonic()
        result = subprocess.run(argv, cwd=ARCHIVE, stdout=stdout, stderr=stderr, check=False)
        elapsed_ms = round((time.monotonic() - started) * 1000)
    write_json("hosted-end.json", {"finished_at": now(), "elapsed_ms": elapsed_ms,
                                   "exit_code": result.returncode})
    return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())
