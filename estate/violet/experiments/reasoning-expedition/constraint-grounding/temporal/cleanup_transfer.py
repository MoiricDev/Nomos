"""Project and collect the matched CleanUp World transfer comparison."""

from argparse import ArgumentParser
import json
from pathlib import Path

from lifted import WHITESPACE, digest, read_rows, wire, write


ARMS = ("standalone", "composed")
PREFIX = "cleanup-transfer"
DOMAIN = "violet-cleanup-transfer-v1"
PREFACE = """Translate the robot navigation instruction to a temporal rule. Each atom red, blue, green, or yellow is true at a time step if the robot is in that named room.
Use space-separated prefix tokens only. F means eventually (including now), G means always from now on, ! means not, & means and, and | means or. F, G, and ! take one complete operand; & and | take two. Use no parentheses.
For example, F & red F blue means reach red and then reach blue. G ! yellow means never occupy yellow. Include all requirements stated in the actual instruction.
Return only one prefix formula, or hold if the instruction leaves the intended room or rule unresolved.
"""


def pairs(path):
    result = {}
    for line in path.read_text(encoding="ascii").splitlines():
        ident, text = line.split("\t")
        if ident in result or not text or len(ident) != 24 or any(c not in "0123456789abcdef" for c in ident):
            raise ValueError("malformed or duplicate public case")
        result[ident] = text
    return result


def prepare(args):
    test, marks = pairs(args.test), pairs(args.marks)
    if len(test) != 24 or tuple(marks) != tuple(test):
        raise ValueError("marker must cover the frozen roster in order")
    requests, plans = [], []
    for index, (case, instruction) in enumerate(test.items()):
        common = PREFACE + "Instruction: " + instruction
        for arm in ARMS if index % 2 == 0 else reversed(ARMS):
            ident = digest(f"{DOMAIN}\0{case}\0{arm}".encode())[:24]
            prompt = common
            if arm == "composed":
                prompt += "\nRoom-marked view (brackets mark room color words): " + marks[case]
            requests.append({"id": ident, "prompt": prompt})
            plans.append({"id": ident, "case": case, "arm": arm})
        plans.append({"id": case, "case": case, "arm": "native"})
    if len({row["id"] for row in plans}) != 72:
        raise ValueError("request identity collision")
    projection = args.output / "requests.jsonl"
    write(projection, "".join(map(wire, requests)))
    write(args.output / "plans.json", wire(plans))
    manifest = {
        "revision": 1, "study": "X-13", "lane": "cleanup-transfer", "input_kind": "cleanup_transfer",
        "model": "gpt-6-luna", "reasoning_effort": "low", "cli_version": "codex-cli 0.167.1",
        "projection_path": str(projection.resolve()), "projection_sha256": digest(projection.read_bytes()),
        "source_revision": args.revision, "call_count": 48, "request_byte_limit": 4096,
        "response_byte_limit": 4096, "call_deadline_seconds": 90,
        "calls": [{"call_id": PREFIX + "-" + row["id"], "input_id": row["id"],
                   "prompt_sha256": digest(row["prompt"].encode())} for row in requests],
    }
    write(args.output / "luna.manifest.json", wire(manifest))
    print(manifest["projection_sha256"])


def collect(args):
    requests = {row["id"]: row["prompt"] for row in read_rows(args.run / "requests.jsonl")}
    plans = json.loads((args.run / "plans.json").read_bytes())
    native = pairs(args.run / "native.tsv")
    hosted = json.loads(args.hosted.read_bytes())["receipts"]
    receipts = {row["input_id"]: row for row in hosted}
    if len(receipts) != len(hosted) or receipts.keys() - requests.keys():
        raise ValueError("unexpected hosted result roster")
    proposals, inputs = [], []
    for plan in plans:
        ident = plan["id"]
        if plan["arm"] == "native":
            text, delivered = native[ident], True
        else:
            receipt = receipts.get(ident)
            if receipt is not None and (
                receipt["prompt_sha256"] != digest(requests[ident].encode())
                or receipt["call_id"] != f"{PREFIX}-{ident}"
                or receipt["model_selector"] != "gpt-6-luna" or receipt["reasoning_effort"] != "low"
            ):
                raise ValueError("unexpected engine or request identity")
            delivered = receipt is not None and receipt["status"] == "delivered"
            text = receipt["delivered_raw_text"] if delivered else ""
            if delivered and digest(text.encode()) != receipt["response_sha256"]:
                raise ValueError("hosted response fails its digest")
        if delivered:
            normalized = (" ".join(token for token in WHITESPACE.split(text) if token)
                          if text.isascii() and len(text) <= 8192 else "__invalid__")
            inputs.append(f"{ident}\t{normalized}\n")
        proposals.append({"id": ident, "delivery": "delivered" if delivered else "unavailable", "text": text})
    write(args.run / "proposals.jsonl", "".join(map(wire, proposals)))
    write(args.gate_input, "".join(inputs))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    for action, fields in ((prepare, ("test", "marks", "output", "revision")),
                           (collect, ("run", "hosted", "gate_input"))):
        mode = commands.add_parser(action.__name__)
        mode.set_defaults(action=action)
        for field in fields:
            mode.add_argument(field, type=str if field == "revision" else Path)
    args = parser.parse_args()
    args.action(args)
