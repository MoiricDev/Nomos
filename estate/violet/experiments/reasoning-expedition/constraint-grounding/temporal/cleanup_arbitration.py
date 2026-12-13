"""Contrast formula review with trace-only review on frozen CleanUp drafts."""

from argparse import ArgumentParser
from collections import Counter
from itertools import combinations, product
import json
from pathlib import Path

from cleanup_transfer import PREFACE, pairs
from lifted import WHITESPACE, digest, wire, write

DOMAIN = "violet-cleanup-arbitration-v1"
ROOMS = ("blue", "green", "red", "yellow")
UNARY = {"F": "finally", "G": "globally", "!": "not"}
BINARY = {"&": "and", "|": "or"}
MARK = "\nRoom-marked view (brackets mark room color words): "
FORMULA_PROMPT = """Choose the formula that best matches the robot instruction. The atoms red, blue, green, and yellow mean the robot occupies that room at a given step. Prefix F means eventually including now, G means always from now, ! means not, & means and, and | means or. Unary operators take one full operand and binary operators take two.
Return only A or B. Return hold if the instruction leaves the choice unresolved or neither formula expresses it.
"""
HISTORY_PROMPT = """Judge whether each room history satisfies everything required by the robot instruction. Each history is independent. Each step lists the robot's occupied room, or outside if it occupies none of the four rooms. After the final listed step, repeat the sequence from the specified repeat step forever.
For each history answer yes if it satisfies the instruction, or no if it does not. Give one space-separated yes/no token per history in their listed order. If the instruction leaves the judgment unresolved, return hold. Return only the tokens or hold.
"""


def tag(case, purpose):
    return digest(f"{DOMAIN}\0{case}\0{purpose}".encode())


def rows(path):
    return [json.loads(line) for line in path.read_bytes().splitlines()]


def seal_requests(run, phase, revision, requests):
    path = run / f"{phase}.requests.jsonl"
    write(path, "".join(map(wire, requests)))
    prefix = f"cleanup-arbitration-{phase}"
    manifest = {
        "revision": 1, "study": "X-13", "lane": prefix, "input_kind": prefix.replace("-", "_"),
        "model": "gpt-6-luna", "reasoning_effort": "low", "cli_version": "codex-cli 0.167.1",
        "projection_path": str(path.resolve()), "projection_sha256": digest(path.read_bytes()),
        "source_revision": revision, "call_count": len(requests), "request_byte_limit": 4096,
        "response_byte_limit": 4096, "call_deadline_seconds": 90,
        "calls": [{"call_id": f"{prefix}-{row['id']}", "input_id": row["id"],
                   "prompt_sha256": digest(row["prompt"].encode())} for row in requests],
    }
    if requests:
        write(run / f"{phase}.manifest.json", wire(manifest))
    print(manifest["projection_sha256"])


def inputs(args):
    test, marks = pairs(args.test), pairs(args.run / "marks.tsv")
    if tuple(test) != tuple(marks) or len(test) != 24:
        raise ValueError("test and marked rosters differ")
    request = [{"id": tag(case, "proposal")[:24],
                "prompt": PREFACE + "Instruction: " + instruction + MARK + marks[case]}
               for case, instruction in test.items()]
    seal_requests(args.run, "propose", args.revision, request)


def collect(args):
    request = rows(args.run / f"{args.phase}.requests.jsonl")
    archived = json.loads(args.hosted.read_bytes())["receipts"]
    by_id = {row["input_id"]: row for row in archived}
    if len(by_id) != len(archived) or by_id.keys() - {row["id"] for row in request}:
        raise ValueError("hosted receipt roster differs")
    proposals, gate_inputs = [], []
    for row in request:
        ident = row["id"]
        receipt = by_id.get(ident)
        if receipt is not None and (receipt["prompt_sha256"] != digest(row["prompt"].encode())
               or receipt["call_id"] != f"cleanup-arbitration-{args.phase}-{ident}"
               or receipt["model_selector"] != "gpt-6-luna" or receipt["reasoning_effort"] != "low"):
            raise ValueError("receipt does not bind this request")
        delivered = receipt is not None and receipt["status"] == "delivered"
        text = receipt["delivered_raw_text"] if delivered else ""
        if delivered:
            if digest(text.encode()) != receipt["response_sha256"]:
                raise ValueError("response digest is incorrect")
            body = (" ".join(token for token in WHITESPACE.split(text) if token)
                    if text.isascii() and len(text) <= 8192 else "__invalid__")
            gate_inputs.append(f"{ident}\t{body}\n")
        proposals.append({"id": ident, "delivery": "delivered" if delivered else "unavailable", "text": text})
    write(args.run / f"{args.phase}.responses.jsonl", "".join(map(wire, proposals)))
    if args.gate_input:
        write(args.gate_input, "".join(gate_inputs))


def parse(text):
    tokens = iter(text.split())

    def expr():
        op = next(tokens, "")
        if op in ROOMS:
            return ("atom", op)
        if op in UNARY:
            return (UNARY[op], expr())
        if op in BINARY:
            return (BINARY[op], expr(), expr())
        raise ValueError("invalid admitted prefix expression")

    result = expr()
    if next(tokens, None) is not None:
        raise ValueError("trailing prefix tokens")
    return result


def bounded_contrast(a, b, evaluate):
    groups, first = {}, None
    alphabet = (None, *ROOMS)
    for length in range(1, 5):
        for loop in range(length):
            for states in product(alphabet, repeat=length):
                trace = tuple(() if room is None else (room,) for room in states)
                bits = tuple(evaluate(term, trace, loop) for term in (a, b))
                if bits[0] == bits[1]:
                    continue
                row = {"states": list(states), "loop_entry": loop, "bits": list(bits)}
                first = first or row
                counts = Counter(states)
                group = (length, loop, states[0], states[-1], *(counts[room] for room in alphabet))
                if opposite := groups.get((group, bits[::-1])):
                    return [opposite, row]
                groups.setdefault((group, bits), row)
    return [first] if first else []


def occupancy_guard():
    return parse("G ! " + "| " * 5 + " ".join(f"& {a} {b}" for a, b in combinations(ROOMS, 2)))


def control(evaluate):
    a, b = map(parse, ("F & red F blue", "F & blue F red"))
    rows = bounded_contrast(a, b, evaluate)
    if len(rows) != 2 or rows[0]["bits"] != rows[1]["bits"][::-1]:
        raise ValueError("crossed witness control failed")


def compare_pair(a, b, exact, evaluate, guard):
    # Identical admitted text shares its formula by construction.
    if a is None or b is None:
        return ("none" if a is None and b is None else "sole"), []
    if a == b:
        return "agree", []
    ta, tb = parse(a), parse(b)
    histories = bounded_contrast(ta, tb, evaluate)
    if histories:
        return "witness", histories
    if exact(ta, tb, ROOMS)["status"] != "distinct":
        return "agree", []
    restricted = exact(("and", guard, ta), ("and", guard, tb), ROOMS)
    if restricted["status"] != "distinct":
        return "occupancy_equiv", []
    states = restricted["witness"]
    if any(len(row) > 1 for row in states):
        raise ValueError("exact room witness violates occupancy constraint")
    return "witness", [{"states": [row[0] if row else None for row in states],
                        "loop_entry": restricted["loop_entry"],
                        "bits": [restricted["reference_bit"], restricted["proposal_bit"]]}]


def review(args):
    from composition_equivalence import compare, evaluate, spot
    if spot.version() != "2.16.3":
        raise ValueError("unexpected Spot version")
    control(evaluate)
    test, native = pairs(args.test), pairs(args.run / "native.tsv")
    admitted = {}
    for line in (args.run / "propose.gate.tsv").read_text(encoding="ascii").splitlines():
        ident, status, formula = line.split("\t")
        if status == "admitted":
            admitted[ident] = formula
    requests, roster = [], []
    guard = occupancy_guard()
    for case, instruction in test.items():
        a_arm = "marked" if int(tag(case, "order")[0], 16) % 2 == 0 else "native"
        if a_arm == "marked":
            a, b = admitted.get(tag(case, "proposal")[:24]), admitted.get(case)
        else:
            a, b = admitted.get(case), admitted.get(tag(case, "proposal")[:24])
        if case in admitted and native[case] != admitted[case]:
            raise ValueError("native formula differs from frozen admission")
        status, histories = compare_pair(a, b, compare, evaluate, guard)
        if int(tag(case, "history-order")[0], 16) % 2:
            histories.reverse()
        roster.append({"case": case, "status": status, "a_arm": a_arm, "a": a, "b": b, "histories": histories})
        if status != "witness":
            continue
        formula = FORMULA_PROMPT + f"Instruction: {instruction}\nA: {a}\nB: {b}"
        history = HISTORY_PROMPT + f"Instruction: {instruction}"
        for index, row in enumerate(histories, 1):
            steps = ", ".join(room or "outside" for room in row["states"])
            history += f"\nHistory {index}: {steps}. Repeat from step {row['loop_entry'] + 1}."
        two = [{"id": tag(case, purpose)[:24], "prompt": prompt}
               for purpose, prompt in (("formula", formula), ("history", history))]
        if len(requests) // 2 % 2:
            two.reverse()
        requests.extend(two)
    write(args.run / "pairs.json", wire(roster))
    seal_requests(args.run, "review", args.revision, requests)


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    for action in (inputs, review, collect):
        child = commands.add_parser(action.__name__)
        child.set_defaults(action=action)
        child.add_argument("run", type=Path)
        if action is collect:
            child.add_argument("phase", choices=("propose", "review"))
            child.add_argument("hosted", type=Path)
            child.add_argument("--gate-input", type=Path)
        else:
            child.add_argument("test", type=Path)
            child.add_argument("revision")
    args = parser.parse_args()
    args.action(args)
