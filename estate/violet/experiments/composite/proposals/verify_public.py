"""Check proposal identities, pool bounds and source-blind selectors with public data."""

import argparse
from collections import defaultdict
from hashlib import sha256
import json
import math
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent.parent / "X-16"))
from wire import canonical_bytes, pool_manifest, read_rows  # noqa: E402


def verify(public, independent, result_dirs):
    requests = {row["id"]: row for row in read_rows(public)}
    cases = {key: pool_manifest(request) for key, request in requests.items()}
    public_by_projection = {row["projection_sha256"]: row["mismatches"] for row in read_rows(independent)}
    registered = json.loads((HERE / "arms.json").read_bytes())
    predictions = defaultdict(dict)
    for result in result_dirs:
        identity = json.loads((result / "identity.json").read_bytes())
        data = (result / "candidate.jsonl").read_bytes()
        if sha256(data).hexdigest() != identity["candidate_sha256"]:
            raise ValueError("frozen candidate stream changed")
        if sha256(public.read_bytes()).hexdigest() != identity["inputs"]["cases_sha256"]:
            raise ValueError("candidate public input changed")
        for line in data.splitlines():
            row = json.loads(line)
            if set(row) != {"id", "arm", "pool", "elapsed_ms"}:
                raise ValueError("invalid grade-free row envelope")
            ident, arm, pool, elapsed_ms = (row[key] for key in ("id", "arm", "pool", "elapsed_ms"))
            if ident not in cases or arm not in registered or arm in predictions[ident]:
                raise ValueError("unexpected or duplicate candidate case/arm")
            if not math.isfinite(elapsed_ms) or elapsed_ms < 0 or not isinstance(pool, list):
                raise ValueError("invalid proposal timing or pool")
            manifest = cases[ident]
            if (not set(pool) <= set(manifest["pool"]) or len(pool) != len(set(pool))
                    or (pool and not elapsed_ms < identity["endpoint_ns"] / 1_000_000)):
                raise ValueError("pool violates public domain, uniqueness or deadline")
            policy = registered[arm]
            quotas = [min(quota["count"], len(manifest["pool"])) for quota in policy["sources"]]
            if pool and not max(quotas) <= len(pool) <= sum(quotas):
                raise ValueError("pool violates frozen quotas")
            if policy["selector"] == "public":
                failures = public_by_projection[manifest["projection_sha256"]]
                if set(failures) != set(manifest["pool"]):
                    raise ValueError("independent public check has a different assignment domain")
                public_tie = {mask: rank for rank, mask in enumerate(manifest["tie_order"])}
                if sorted(pool, key=lambda mask: (failures[mask], public_tie[mask])) != pool:
                    raise ValueError("public selector order differs from independent check")
            elif policy["selector"] == "fixed":
                digest = bytes.fromhex(manifest["projection_sha256"])
                if sorted(pool, key=lambda mask: (
                    sha256(b"violet/composite/v1/fixed\0" + digest + mask.encode("ascii")).digest(), mask
                )) != pool:
                    raise ValueError("fixed selector order differs from independent check")
            predictions[ident][arm] = pool

    candidate_arm_counts = defaultdict(int)
    for arms in predictions.values():
        for arm, pool in arms.items():
            candidate_arm_counts[arm] += 1
            for suffix in ("-fixed", "-unary"):
                alternate = arms.get(arm + suffix)
                if pool and alternate and set(pool) != set(alternate):
                    raise ValueError("selector ablation changed the proposal pool")
        for source in ("retrieval", "opendcoder"):
            mixed = arms.get(f"mix-grammar-{source}-4x4")
            grammar = arms.get("grammar-8")
            other = arms.get(f"{source}-8")
            if mixed and grammar and other and not set(mixed) <= (set(grammar) | set(other)):
                raise ValueError("mixture added a proposal from outside the measured sources")

    if not candidate_arm_counts or not all(n == len(requests) for n in candidate_arm_counts.values()):
        raise ValueError("measured arms must account for every assigned case")
    return {"cases": len(requests), "arms": dict(sorted(candidate_arm_counts.items())),
            "records": sum(candidate_arm_counts.values())}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("public", type=Path)
    parser.add_argument("independent_public_mismatches", type=Path)
    parser.add_argument("results", type=Path, nargs="+")
    args = parser.parse_args()
    print(canonical_bytes(verify(args.public, args.independent_public_mismatches, args.results)).decode())


if __name__ == "__main__":
    main()
