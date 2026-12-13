#!/usr/bin/env python3
"""Report a closed study attempt and check exact signed FabricO11y visibility."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

from lifecycle import (IDENTIFIER, digest_file, directory, private_directory, read_record,
                       save_new, verify_files)


ROOT = Path(__file__).resolve().parents[2]
REPORT = ROOT / "experiments/composite/fabric/report"


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"),
                      allow_nan=False).encode()


def publication(attempt, campaign, lane, summary, study="X-30"):
    private_directory(attempt)
    terminal_path = attempt / "terminal.json"
    terminal = read_record(terminal_path)
    if terminal["attempt"] != attempt.name:
        raise ValueError("terminal manifest belongs to another attempt")
    verify_files(attempt, terminal["files"])
    launch = read_record(attempt / "launch.json")
    record = {
        "record_id": f"violet.{study.lower().replace('-', '')}.{lane}.{attempt.name}",
        "study": study,
        "kind": "bounded_attempt",
        "status": terminal["status"],
        "worker_seconds_charged": terminal["charged_seconds"],
        "revision": launch["revision"],
        "terminal_sha256": digest_file(terminal_path)["sha256"],
        "summary": summary,
    }
    records = directory(campaign / "records")
    payload = records / f"{record['record_id']}.json"
    if not payload.exists():
        save_new(payload, record)
    elif read_record(payload) != record:
        raise ValueError("the published record ID already binds different evidence")
    answer = subprocess.run([REPORT, campaign, payload, "--query-timeout", "5"],
                            capture_output=True, check=False)
    if answer.returncode != 0:
        raise ValueError(f"Fabric report did not become query-visible (exit {answer.returncode})")
    receipt = json.loads(answer.stdout)
    coverage = receipt["query_coverage"]
    if (not receipt["query_visible"] or not coverage["complete"] or coverage["truncated"]
            or receipt["record_id"] != record["record_id"]
            or receipt["record_sha256"] != sha256(canonical(record)).hexdigest()):
        raise ValueError("Fabric did not return complete matching canonical evidence")
    return {field: receipt[field] for field in ("report_id", "record_id", "record_sha256", "canonical_id")}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("attempt", help="closed attempt ID")
    parser.add_argument("lane", choices=("lifecycle", "media", "pusht", "state", "verification", "native", "publisher"))
    parser.add_argument("summary", type=Path, help="sanitized aggregate JSON")
    parser.add_argument("--study", choices=("X-30", "X-31", "X-32"), default="X-30")
    args = parser.parse_args()
    if not IDENTIFIER.fullmatch(args.attempt) or len(args.attempt) > 90:
        raise ValueError("invalid attempt ID")
    if args.summary.stat().st_size > 16384:
        raise ValueError("aggregate exceeds 16 KiB")
    summary = json.loads(args.summary.read_bytes())
    if not isinstance(summary, dict):
        raise ValueError("summary must be a sanitized JSON object")
    archive = Path("/data/violet") / f"{args.study.lower().replace('-', '')}-runs"
    private_directory(archive)
    campaign = directory(archive / "telemetry")
    receipt = publication(archive / "attempts" / args.attempt, campaign, args.lane, summary, args.study)
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, KeyError, ValueError) as error:
        sys.exit(f"Violet study reporting: {error}")
