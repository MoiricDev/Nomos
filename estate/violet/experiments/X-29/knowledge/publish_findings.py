"""Publish current reviewed claims and supersessions and verify their FabricO11y readback."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
REPORT = HERE.parents[1] / "composite/fabric/report"


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign", type=Path)
    args = parser.parse_args()
    campaign = args.campaign.resolve()
    directory = campaign / "records"
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    data = (HERE / "claims.json").read_bytes()
    source = json.loads(data)
    rows = []
    for field, kind in (("claims", "reviewed_finding"), ("supersessions", "finding_supersession")):
        for entry in source[field]:
            version = hashlib.sha256(json.dumps(entry, sort_keys=True).encode()).hexdigest()[:12]
            ident = "violet.x29.knowledge." + entry["id"] + "." + version
            record = {"record_id": ident, "study": "X-29", "kind": kind, **entry}
            payload = json.dumps(record, sort_keys=True) + "\n"
            path = directory / (ident + ".json")
            if path.exists():
                if path.read_text() != payload:
                    raise ValueError(f"conflicting bytes at {path}")
            else:
                with path.open("x") as handle:
                    handle.write(payload)
            output = subprocess.check_output([REPORT, campaign, path, "--query-timeout", "5"])
            receipt = json.loads(output)
            expected = hashlib.sha256(canonical(record)).hexdigest()
            if (not receipt["query_visible"] or not receipt["query_coverage"]["complete"]
                    or receipt["record_id"] != ident or receipt["record_sha256"] != expected):
                raise ValueError(f"canonical readback failed for {ident}")
            keys = ("report_id", "record_sha256", "record_id", "canonical_id")
            rows.append({"knowledge_id": entry["id"], **{k: receipt[k] for k in keys}})
    print(json.dumps({"claim_manifest_sha256": hashlib.sha256(data).hexdigest(), "records": rows},
                     indent=2))


if __name__ == "__main__":
    main()
