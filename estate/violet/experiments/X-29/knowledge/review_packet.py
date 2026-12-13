"""Build a public Astra review packet from released study evidence."""
import argparse
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
STUDY = HERE.parent


def digest(data):
    return hashlib.sha256(data).hexdigest()


def wire(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":")).encode()


def build(decision_path, manifests):
    claims_path = HERE / "claims.json"
    source = json.loads(claims_path.read_bytes())
    receipts = json.loads((STUDY / "runs/fabric-map/knowledge.json").read_bytes())
    if receipts["claim_manifest_sha256"] != digest(claims_path.read_bytes()):
        raise ValueError("claim visibility manifest is for a different revision")
    rows = receipts["records"]
    verified = {row["knowledge_id"]: row for row in rows}
    ids = [row["id"] for row in source["claims"] + source["supersessions"]]
    if len(rows) != len(set(ids)) or set(verified) != set(ids):
        raise ValueError("claim and supersession receipts must match one-to-one")

    decision_bytes = decision_path.read_bytes()
    decisions = json.loads(decision_bytes)["decisions"]
    gates = {name: {key: decision[key] for key in ("verdict", "family_p", "holm_p",
                                                    "unavailable_comparisons", "missing_gates", "failed_gates")}
             for name, decision in decisions.items()}
    if set(gates) != {"h1", "h2", "h3"}:
        raise ValueError("expected all three registered decisions")
    current_claims = {row["id"] for row in source["claims"]}
    successors = {row["to"]: row["from"] for row in source["supersessions"]}
    lineage = []
    for row in source["supersessions"]:
        latest = row["from"]
        prior = {row["to"]}
        while latest not in current_claims:
            if latest in prior or latest not in successors:
                raise ValueError("supersession does not reach a current finding")
            prior.add(latest)
            latest = successors[latest]
        item = {"previous": row["to"], "current": latest,
                "fabric_report": verified[row["id"]]["report_id"]}
        if row["from"] != latest:
            item["immediate_successor"] = row["from"]
        lineage.append(item)
    evidence = {
        "charter_decision_sha256": digest(decision_bytes),
        "decisions": gates,
        "coverage": [],
        "findings": [{"finding": row["text"], "reviewer": row["reviewer"],
                      "claim": row["id"], "fabric_report": verified[row["id"]]["report_id"]}
                     for row in source["claims"]],
        "supersessions": lineage,
    }
    for path in manifests:
        data = path.read_bytes()
        coverage = json.loads(data)
        count = coverage["verified_query_receipts"]
        if count != len(coverage["modules"]) or count != len({r["report_id"] for r in coverage["modules"]}):
            raise ValueError("invalid coverage receipt count")
        evidence["coverage"].append({"revision": coverage["source_commit"], "registered_entries": count,
                                     "manifest_sha256": digest(data)})
    evidence["record_id"] = "x29-astra-" + digest(wire(evidence))[:24]
    return {
        "campaign": "composite-v1", "stage": "x29-research-checkpoint",
        "preregistration": {"study": "X-29", "charter_sha256": digest(
            (STUDY.parent / "reasoning-expedition/decision-charter.md").read_bytes())},
        "evidence": evidence, "evidence_sha256": digest(wire(evidence)),
        "allowed_pivot": "Prioritize the next discriminating experiment. Preserve the registered adoption criteria, "
                         "prior runs and held-out rosters. Describe missing comparisons explicitly."
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("decision", type=Path, help="released X-29 statistical decision JSON")
    parser.add_argument("coverage", type=Path, nargs="+", help="verified public architecture map manifests")
    args = parser.parse_args()
    print(json.dumps(build(args.decision, args.coverage), ensure_ascii=False, indent=2))
