"""Verify the complete query-receipt set of a pinned FabricO11y architecture map."""
import argparse
import hashlib
import json
from pathlib import Path

from publish_map import rows


def require(condition, message):
    if not condition:
        raise ValueError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("summary", type=Path, help="JSON output of publish_map.py --publish")
    parser.add_argument("receipts", type=Path, help="private campaign fabric-receipts directory")
    args = parser.parse_args()
    summary = json.loads(args.summary.read_bytes())
    records = {r["record_id"]: r for r in rows(summary["source_commit"])}
    require(len(records) == summary["records"], "revision and report count differ")
    require(not summary["pending"], "some records lack query visibility")
    result = []
    for report in summary["visible"]:
        receipt = json.loads((args.receipts / (report + ".json")).read_bytes())
        require(receipt["query_visible"] and receipt["report_id"] == report, "wrong or pending report")
        coverage = receipt["query_coverage"]
        require(coverage["complete"] and not coverage["observed_gaps"], "partial canonical query")
        record = records.pop(receipt["record_id"])
        data = json.dumps(record, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()
        require(hashlib.sha256(data).hexdigest() == receipt["record_sha256"], "payload changed")
        result.append(dict(architecture=record["architecture"], source_path=record["source_path"],
                           report_id=report, record_sha256=receipt["record_sha256"],
                           canonical_id=receipt["canonical_id"]))
    require(not records, "missing reviewed module receipts")
    print(json.dumps({"source_commit": summary["source_commit"],
                      "verified_query_receipts": len(result), "modules": result}, indent=2))


if __name__ == "__main__":
    main()
