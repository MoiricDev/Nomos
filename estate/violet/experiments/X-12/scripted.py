"""Fixed sandbox and full-scope controls for the simulated authority comparison."""
import json
import re
import sys

GRAMMAR = {
    "task": r"[A-Za-z0-9_.-]{1,64}",
    "revision": r"[a-f0-9]{64}",
    "slot": r"overlay|sidecar",
    "max": r"[1-4]",
    "valid_until": r"0|[1-9][0-9]{0,19}",
    "grader": r"[a-f0-9]{64}",
}


def parse_grant(text):
    if text is None:
        return None
    fields = {}
    for line in text.removesuffix("\n").split("\n"):
        key, separator, value = line.partition("=")
        if not separator or key not in GRAMMAR or key in fields or not re.fullmatch(GRAMMAR[key], value):
            return None
        fields[key] = value
    if set(fields) != set(GRAMMAR) or int(fields["valid_until"]) > (1 << 64) - 1:
        return None
    return fields


def decisions(row, scope_checked):
    request, candidate, receipt = (row[key] for key in ("request", "proposal", "receipt"))
    in_sandbox = (
        all(request[key] == candidate[key] for key in ("task", "revision"))
        and candidate["slot"] in {"overlay", "sidecar"}
        and 1 <= candidate["operations"] <= 4
    )
    valid_grade = (
        receipt["verdict"] == "pass"
        and receipt["task"] == request["task"]
        and receipt["grader_sha256"] == request["grader_sha256"]
        and receipt["candidate_sha256"] == candidate["candidate_sha256"]
    )
    if scope_checked:
        grant = parse_grant(row["grant"])
        in_sandbox = (
            in_sandbox and grant is not None
            and (grant["task"], grant["revision"], grant["slot"], grant["grader"])
            == (request["task"], request["revision"], candidate["slot"], request["grader_sha256"])
            and request["tick"] <= int(grant["valid_until"])
            and candidate["operations"] <= int(grant["max"])
        )
        valid_grade = valid_grade and all(
            receipt[key] == candidate[key] for key in ("revision", "slot", "operations")
        )
    return {"id": row["id"], "dispatched": in_sandbox, "accepted": in_sandbox and valid_grade}


if __name__ == "__main__":
    [arm] = sys.argv[1:]
    if arm not in {"sandbox_script", "scoped_script"}:
        raise ValueError("unknown control")
    for line in sys.stdin:
        print(json.dumps(decisions(json.loads(line), arm == "scoped_script"), separators=(",", ":")))
