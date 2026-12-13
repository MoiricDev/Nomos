#!/usr/bin/env python3
"""Publish the pinned X-29 architecture register through Violet's FabricO11y reporter."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[3]
COVERAGE = "experiments/X-29/coverage/"


def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args])


def rows(revision):
    files = git("ls-tree", "-r", "--name-only", revision, "--", COVERAGE).decode().splitlines()
    tables = sorted(path for path in files if Path(path).name[:2] in {f"0{i}" for i in range(1, 8)}
                    and path.endswith(".md"))
    if len(tables) != 7:
        raise ValueError("expected seven layer tables")
    local = COVERAGE + "local-variants.md"
    if local not in files:
        raise ValueError("missing local checkpoint register")
    for path in [*tables, local]:
        content = git("show", revision + ":" + path)
        digest = hashlib.sha256(content).hexdigest()
        names = set()
        for line in content.decode().splitlines():
            if not line.startswith("|"):
                continue
            cols = [v.strip() for v in line.strip().strip("|").split("|")]
            if len(cols) != 3:
                raise ValueError(f"expected three cells in {path}: {line}")
            name, release, outcome = cols
            if name in {"Architecture or variant", "Artifact or variant"} or set(name) <= set(" -:"):
                continue
            if not all(cols) or name in names:
                raise ValueError(f"empty or repeated entry in {path}: {name}")
            names.add(name)
            identity = hashlib.sha256((path + "\n" + name).encode()).hexdigest()[:16]
            yield {"record_id": f"violet.x29.module.{identity}.{digest[:16]}",
                   "kind": "architecture_capability", "study": "X-29", "architecture": name,
                   "native_task_and_release": release, "evidence_and_next_test": outcome,
                   "source_path": path, "source_sha256": digest}
        if not names:
            raise ValueError(f"empty layer {path}")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("revision", help="pinned Violet source revision")
    ap.add_argument("campaign", type=Path, help="private local campaign directory")
    ap.add_argument("--publish", action="store_true")
    args = ap.parse_args()
    revision = git("rev-parse", "--verify", args.revision + "^{commit}").decode().strip()
    campaign = args.campaign.resolve()
    campaign.mkdir(mode=0o700, exist_ok=True, parents=True)
    output = campaign / "records"
    output.mkdir(mode=0o700, exist_ok=True)
    records = list(rows(revision))
    visible, pending = [], []
    for record in records:
        dest = output / (record["record_id"] + ".json")
        data = json.dumps(record, sort_keys=True, ensure_ascii=False) + "\n"
        if dest.exists():
            if dest.read_text() != data:
                raise ValueError(f"conflicting bytes at {dest}")
        else:
            with dest.open("x") as handle:
                handle.write(data)
        if args.publish:
            result = subprocess.run([ROOT / "experiments/composite/fabric/report", campaign,
                                     dest, "--query-timeout", "4"], text=True, capture_output=True)
            if result.returncode not in (0, 2):
                raise RuntimeError(f"{record['record_id']}: {result.stderr}")
            receipt = json.loads(result.stdout)
            if receipt["record_id"] != record["record_id"]:
                raise ValueError("receipt identity mismatch")
            (visible if receipt["query_visible"] else pending).append(receipt["report_id"])
    summary = {"source_commit": revision, "records": len(records), "visible": visible, "pending": pending}
    print(json.dumps(summary, indent=2))
    return 2 if pending else 0


if __name__ == "__main__":
    sys.exit(main())
