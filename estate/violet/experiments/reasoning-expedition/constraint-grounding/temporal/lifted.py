"""Project public warehouse instructions and wire sealed proposals to Rust checkers."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import re

from project import PROPOSITIONS, SOURCE, action_atom, trace_mask

PREFACE = """Translate the instruction into one temporal formula. Proposition names stand for Boolean facts at each time step. Return the formula alone on one line, using only the permitted propositions, these operator words, spaces and parentheses.
Prefix operators: not negates; next means on the next step; finally means eventually, including the current step; globally means at all steps.
Binary operators: and, or, implies, double_implies (both directions), until (right side must eventually hold, with left side holding until then). Put parentheses around the operands of compound expressions where needed to make the intended grouping clear.
"""
WHITESPACE = re.compile(r"[ \t\r\n\v\f]+")
ARMS = ("qwen", "luna")


def digest(data):
    return sha256(data).hexdigest()


def wire(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n"


def write(path, value):
    with path.open("x", encoding="utf-8") as stream:
        stream.write(value)


def read_rows(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def selected(source):
    if digest(source.read_bytes()) != SOURCE:
        raise ValueError("unexpected public warehouse release")
    groups = {}
    for row in read_rows(source):
        key = digest(f"violet-vltl-lifted-v1\0{row['id']}".encode())
        template = tuple(row["grounded_tl"])
        if template not in groups or key < groups[template][0]:
            groups[template] = key, row
    result = [(key[:24], row) for key, row in sorted(groups.values())]
    if len(result) != 25 or len({ident for ident, _ in result}) != 25:
        raise ValueError("unexpected warehouse template roster")
    return result


def prepare(args):
    output = args.output.resolve(strict=True)
    requests = [{"id": ident,
                 "prompt": (PREFACE + f"Permitted propositions: {', '.join(sorted(row['prop_dict']))}\n"
                            f"Instruction: {' '.join(row['lifted_sentence'])}")}
                for ident, row in selected(args.source)]
    write(output / "requests.jsonl", "".join(map(wire, requests)))
    projection = output / "luna.requests.jsonl"
    common = requests[:8]
    write(projection, "".join(map(wire, common)))
    manifest = {
        "revision": 1, "study": "X-13", "lane": "warehouse-lifted", "input_kind": "vltl_lifted",
        "model": "gpt-6-luna", "reasoning_effort": "low", "cli_version": "codex-cli 0.167.1",
        "projection_path": str(projection), "projection_sha256": digest(projection.read_bytes()),
        "source_revision": args.revision, "call_count": 8,
        "request_byte_limit": 4096, "response_byte_limit": 4096, "call_deadline_seconds": 90,
        "calls": [{"call_id": "vltl-lifted-" + row["id"], "input_id": row["id"],
                   "prompt_sha256": digest(row["prompt"].encode())} for row in common],
    }
    write(output / "luna.manifest.json", wire(manifest))
    for name in ("requests.jsonl", "luna.requests.jsonl", "luna.manifest.json"):
        print(f"{digest((output / name).read_bytes())}  {name}")


def collect(args):
    requests = read_rows(args.requests)
    qwen = read_rows(args.qwen)
    if len(requests) != 25 or len(qwen) != 25:
        raise ValueError("incomplete local proposal roster")
    proposals = []
    for request, result in zip(requests, qwen, strict=True):
        if (request["id"] != result["id"] or not isinstance(result["text"], str)
                or digest(request["prompt"].encode()) != result["prompt_sha256"]):
            raise ValueError("local output does not bind its prompt")
        proposals.append({"arm": "qwen", "id": request["id"], "delivery": "delivered", "text": result["text"]})
    hosted = json.loads(args.hosted.read_bytes())["receipts"] if args.hosted.is_file() else []
    by_id = {row["input_id"]: row for row in hosted}
    if len(by_id) != len(hosted) or by_id.keys() - {row["id"] for row in requests[:8]}:
        raise ValueError("hosted output has an unexpected case identity")
    for request in requests[:8]:
        ident = request["id"]
        row = by_id.get(ident)
        if row is not None and (row["prompt_sha256"] != digest(request["prompt"].encode())
                                or row["call_id"] != "vltl-lifted-" + ident
                                or row["model_selector"] != "gpt-6-luna" or row["reasoning_effort"] != "low"):
            raise ValueError("hosted output does not bind the requested model and prompt")
        delivered = row is not None and row["status"] == "delivered"
        text = row["delivered_raw_text"] if delivered else ""
        if delivered and digest(text.encode()) != row["response_sha256"]:
            raise ValueError("hosted text differs from the terminal receipt")
        proposals.append({"arm": "luna", "id": ident, "delivery": "delivered" if delivered else "unavailable",
                          "text": text})
    write(args.output, "".join(map(wire, proposals)))
    print(digest(args.output.read_bytes()))


def candidates(args):
    mask = {ident: sum(PROPOSITIONS[name] for name in row["prop_dict"]) for ident, row in selected(args.source)}
    lines = {arm: [] for arm in ARMS}
    for proposal in read_rows(args.proposals):
        if proposal["delivery"] == "delivered":
            text = proposal["text"]
            normalized = (" ".join(token for token in WHITESPACE.split(text) if token)
                          if text.isascii() and len(text) <= 8192 else "__invalid__")
            ident = proposal["id"]
            lines[proposal["arm"]].append(f"{ident}\t{mask[ident]}\t{normalized}\n")
    for arm in ARMS:
        write(args.output / f"{arm}.gate-input.tsv", "".join(lines[arm]))


def queries(args):
    known = dict(selected(args.source))
    for arm in ARMS:
        pairs, witnesses = [], []
        for line in (args.gates / f"{arm}.gate.tsv").read_text().splitlines():
            ident, status, candidate = line.split("\t")
            if status != "admitted":
                continue
            row = known[ident]
            atoms = {action_atom(item): PROPOSITIONS[name] for name, item in row["prop_dict"].items()}
            if len(atoms) != len(row["prop_dict"]):
                raise ValueError("unexpected aliasing in warehouse groundings")
            for index, field in enumerate(("good_trace", "bad_trace")):
                states = trace_mask(row[field], atoms)
                pairs.append(f"{ident}-{index}\t{candidate}\t{states}\n")
            mask = sum(atoms.values())
            allowed = sum(1 << state for state in range(8) if state & ~mask == 0)
            edges = ",".join([str(allowed)] * 8)
            original = " ".join(row["grounded_tl"])
            witnesses.append(f"{ident}\t{original}\t{candidate}\t{allowed}\t{allowed}\t{edges}\n")
        write(args.output / f"{arm}.pairs-input.tsv", "".join(pairs))
        write(args.output / f"{arm}.witness-input.tsv", "".join(witnesses))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="phase", required=True)
    for run, fields in ((prepare, ("source", "output", "revision")),
                        (collect, ("requests", "qwen", "hosted", "output")),
                        (candidates, ("source", "proposals", "output")),
                        (queries, ("source", "gates", "output"))):
        subparser = subparsers.add_parser(run.__name__)
        subparser.set_defaults(run=run)
        for name in fields:
            subparser.add_argument(name, type=str if name == "revision" else Path)
    args = parser.parse_args()
    args.run(args)
