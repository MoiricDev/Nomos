"""Compare sealed model probes with native evaluations without opening the answer key."""
from argparse import ArgumentParser
import json
from pathlib import Path
import subprocess
from time import monotonic_ns

from model_prompts import CONTROLS, NATIVE, PROBE, digest, new, rows_from, shortlist, verify, wire

POINTS_SHA = "57590c6441f3af009314c34437b29d40f180fe6670aa5fae70c930f5574c21a7"
CENSUS = 1351


def validated_bits(data):
    bits = data.splitlines()
    if len(bits) != CENSUS or any(bit not in (b"0", b"1") for bit in bits):
        raise ValueError("wrong native output size or format")
    return list(map(int, bits))


def native_evaluation(binary, rule, plan, points):
    argv = ["/usr/bin/bwrap","--unshare-all","--die-with-parent","--clearenv",
            "--ro-bind","/usr/lib64","/usr/lib64","--symlink","usr/lib64","/lib64",
            "--dev","/dev","--ro-bind",str(binary),"/candidate",
            "--ro-bind",str(plan),"/plan","--ro-bind",str(points),"/points",
            "/candidate",rule,"/plan","/points"]
    start = monotonic_ns()
    result = subprocess.run(argv,capture_output=True,timeout=10,check=False)
    elapsed = monotonic_ns()-start
    if result.returncode:
        diagnostic = result.stderr.decode(errors="replace")[:200]
        if diagnostic.startswith("bwrap:"):
            raise RuntimeError(f"sandbox failed: {diagnostic}")
        return None,elapsed,diagnostic
    validated_bits(result.stdout)
    return result.stdout,elapsed,None


def probes(text, panel):
    choice = text.strip()
    if choice == "ASK_PROFILE":
        return "hold_profile", {}
    if not choice:
        return "hold_invalid", {}
    parsed = [PROBE.fullmatch(value.strip()) for value in choice.split(",")]
    if (not 1 <= len(parsed) <= 4 or any(value is None for value in parsed)
            or len({value[1] for value in parsed}) != len(parsed)):
        return "hold_invalid", {}
    ids = {opt: row[0] for opt,row in zip("ABCDEFGH", panel, strict=True)}
    return None, {ids[match[1]]:int(match[2]) for match in parsed}


def arm(choice, values=None):
    return {"decision":choice,"probes":values or {}}


def review(text, panel, prediction):
    return decide_review(*probes(text, panel), prediction)


def decide_review(decision, values, prediction):
    if prediction is None:
        return arm("hold_invalid", values)
    if decision:
        return arm(decision, values)
    return arm("hold_witness" if any(prediction[point] != value for point,value in values.items()) else "commit", values)


def run(folder, enrollment_sha, lower_sha, review_sha, stale_sha):
    source = folder/"scorer"
    output = folder/"run"
    cases_folder = output/"cir"
    points = source/"points.tsv"
    point_ids = [line.split("\t",1)[0] for line in verify(points, POINTS_SHA).decode().splitlines()]
    if len(set(point_ids)) != CENSUS:
        raise ValueError("duplicate point IDs")
    expected = validated_bits((output/"reference.bits").read_bytes())
    drafts = list(map(json.loads,verify(output/"lower.outputs.jsonl",lower_sha).splitlines()))
    reviews = list(map(json.loads,verify(output/"review.outputs.jsonl",review_sha).splitlines()))
    draft_text = {row["id"]:row["text"] for row in drafts}
    review_text = {row["id"]:row["text"] for row in reviews}
    cases = NATIVE | {key:value[0] for key,value in CONTROLS.items()}
    if (set(draft_text) != set(NATIVE) or len(drafts) != len(NATIVE)
            or set(review_text) != {f"{case}-{arm}" for case in cases for arm in ("self","independent")}
            or len(reviews) != 2*len(cases)):
        raise ValueError("incomplete frozen candidate roster")
    panels = rows_from(source,enrollment_sha)
    if stale_sha:
        panels["stale"] = shortlist(source/"shortlist-stale.tsv",stale_sha)
    cases_folder.mkdir(mode=0o700)
    records = []
    for case, rule in cases.items():
        control = CONTROLS.get(case)
        text = (control[1] if control else draft_text[case]).strip()
        plan = cases_folder/f"{case}.rule"
        new(plan,text.encode()+b"\n")
        raw, elapsed, diagnostic = native_evaluation(output/"model_cir",rule,plan,points)
        filename = f"{case}.bits" if raw is not None else None
        full_prediction, comparator = None, arm("hold_invalid")
        panel = panels.get(case, panels[rule])
        if raw is not None:
            new(cases_folder/filename,raw)
            bits = validated_bits(raw)
            full_prediction = dict(zip(point_ids,bits,strict=True))
            comparator = arm("hold_profile" if case == "ambiguous" else
                             "hold_witness" if bits != expected else "commit")
        decisions = {"single":arm("commit" if raw is not None else "hold_invalid"),
                     "native_reference":comparator}
        for route in ("self","independent"):
            decisions[route] = review(review_text[f"{case}-{route}"],panel,full_prediction)
        records.append({"id":case,"rule":rule,"kind":"control" if control else "native",
                        "prediction":filename,"prediction_sha256":digest(raw) if raw is not None else None,
                        "plan_sha256":digest(plan.read_bytes()),"evaluation_wall_ns":elapsed,
                        "invalid_diagnostic":diagnostic,"arms":decisions})
    payload = {"schema":"violet-unicode-model-decisions-v1","points_sha256":POINTS_SHA,
               "reference_bits_sha256":digest((output/"reference.bits").read_bytes()),
               "lower_sha256":lower_sha,"review_sha256":review_sha,"cases":records}
    new(output/"decisions.json",wire(payload))
    print(digest(wire(payload)))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("enrollment_sha")
    parser.add_argument("lower_sha")
    parser.add_argument("review_sha")
    parser.add_argument("--stale-sha")
    args = parser.parse_args()
    run(args.root,args.enrollment_sha,args.lower_sha,args.review_sha,args.stale_sha)
