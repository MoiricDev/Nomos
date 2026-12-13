"""Choose at most one X-23 pipeline using both closed development blocks."""
from pathlib import Path
from archive import digest, read

MIXES = ("mix-grammar-retrieval-4x4", "mix-grammar-opendcoder-4x4")
SELECTORS = ("", "-fixed", "-unary")


def nominate(archive):
    import json
    blocks = []
    hashes = []
    methods = []
    for stage in ("dev-01", "dev-02"):
        decision = archive / "records" / f"{stage}.decision.json"
        observation = archive / "records" / f"{stage}.observation.json"
        data = archive / "graded" / f"{stage}.jsonl"
        if (read(decision)["observation_sha256"] != digest(observation.read_bytes())
                or read(observation)["score_sha256"] != digest(data.read_bytes())):
            raise ValueError("development evidence differs from the reviewed packet")
        methods.append(read(archive / "scoring" / stage / "methods.json"))
        cohort = read(archive / "cohorts" / f"{stage}.json")["ids"]
        rows = [json.loads(line) for line in data.read_bytes().splitlines()]
        if len(rows) != 16 or {r["id"] for r in rows} != set(cohort):
            raise ValueError("incomplete development block")
        blocks.append(rows)
        hashes.append(digest(observation.read_bytes()))
    rows = blocks[0] + blocks[1]
    if len({r["id"] for r in rows}) != 32:
        raise ValueError("development blocks overlap")
    if "luna-low" in rows[0]["arms"]:
        behavior = [read(archive / "scoring" / s / "provider-method.json")["behavior_sha256"]
                    for s in ("dev-01", "dev-02")]
        if behavior[0] != behavior[1]:
            raise ValueError("Luna behavior contract changed across blocks")
    if methods[0] != methods[1]:
        raise ValueError("development methods changed across blocks")
    common = set.intersection(*(set(r["arms"]) for r in rows))
    def stats(arm):
        scores = [r["arms"][arm] for r in rows]
        if any(s.get("attempted") is False for s in scores):
            raise ValueError("unresolved attempt")
        elapsed = [s["elapsed_ms"] for s in scores
                   if s.get("elapsed_available", True) and s.get("elapsed_ms") is not None]
        return {"first": sum(s["first"] for s in scores), "covered": sum(s["covered"] for s in scores),
                "invalid": sum(not s.get("valid", True) for s in scores),
                "total_ms": sum(elapsed) if len(elapsed) == 32 else None}
    scores = {arm: stats(arm) for arm in common}
    grammar = ["grammar-8" + suffix for suffix in SELECTORS]
    if not set(grammar) <= common:
        raise ValueError("one or more required grammar controls are missing")
    def ordering(arm):
        s = scores[arm]
        return (-s["first"], s["total_ms"] if s["total_ms"] is not None else float("inf"), arm)
    best = min(grammar, key=ordering)
    eligible = []
    for base in MIXES:
        for suffix in SELECTORS:
            name = base + suffix
            if name not in common:
                continue
            treatment = scores[name]
            if (treatment["invalid"] or treatment["first"] - scores[best]["first"] < 2
                    or (suffix == "-unary" and (base not in common or treatment["first"] - scores[base]["first"] < 2))):
                continue
            eligible.append(name)
    selected = min(eligible, key=ordering) if eligible else None
    return {"decision": "advance" if selected else "not_promoted", "chosen_arm": selected,
            "local_control": best, "development_cases": 32, "arms": scores,
            "development_packet_sha256": hashes}
