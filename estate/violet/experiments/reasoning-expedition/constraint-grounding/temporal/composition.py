"""Project paired warehouse prompts and compare grounded drafts by native replay."""
from argparse import ArgumentParser
from collections import defaultdict
from itertools import combinations, product
import json
from pathlib import Path
import re

from binding import rows_from
from lifted import WHITESPACE, digest, read_rows, selected, wire, write
from project import PROPOSITIONS, action_atom, trace_mask

LEXICON = "3f47d5fc6eeced1a25310a21c4cceb49600ca0eec01505b0b90bbd6cf10ca178"
SCAN = "06afe0cda9fc1d50bbacc7abb6d7e36416808e0f38493eb12052dcf54cd8ae61"
ARMS = ("standalone", "composed")
COUNTS = {"single": 2, "two": 2, "three": 1, "repeat": 1, "ambiguous": 2}
FRESH_COUNTS = {"single": 6, "two": 6, "three": 4, "repeat": 4, "ambiguous": 4}
PRIOR_PLAN = "c7328debbd23dd162b368fd0f0a088bdbfbde4a39e22530a9fc3f0d6b058e5b2"
PREFACE = """Translate the original warehouse instruction to a grounded temporal rule using the catalog below.
Return one line: FORMULA || prop_1=ATOM;prop_2=ATOM (include only the roles you use, at most three). Each ATOM must be exact canonical syntax: idle, get_help, search(item), pickup(item), or deliver(item,location). Arguments are ordered, with no internal spaces. One role per distinct atom. Each Boolean proposition tests whether that canonical action occurs at a time step.
Use parentheses and these operator words only: not (negation), next (next step), finally (eventually including now), globally (every step), and, or, implies, double_implies (both directions), until (right side eventually holds, left side holds before then). Make scope explicit with parentheses. Use the exact word hold if the catalog and instruction leave multiple plausible action/object bindings. Return only the one-line draft or hold.
"""
FRESH_PREFACE = """Translate the original warehouse instruction to a grounded temporal rule using the catalog below.
Return one line: FORMULA || prop_1=ATOM;prop_2=ATOM (include only the roles you use, at most three).
The only atomic names on the left side are prop_1, prop_2, and prop_3. Put canonical action names on the right side only. For example: globally (prop_1 implies next (prop_2)) || prop_1=idle;prop_2=get_help
Each ATOM must be exact canonical syntax: idle, get_help, search(item), pickup(item), or deliver(item,location). Arguments are ordered, with no internal spaces. One role per distinct atom. Each Boolean proposition tests whether that canonical action occurs at a time step.
Use parentheses and these operator words only: not (negation), next (next step), finally (eventually including now), globally (every step), and, or, implies, double_implies (both directions), until (right side eventually holds, left side holds before then). Make scope explicit with parentheses.
Use the exact word hold if the catalog and instruction leave multiple plausible action/object bindings. Return only the one-line draft or hold.
"""


def checked_text(path, expected):
    payload = path.read_bytes()
    if digest(payload) != expected:
        raise ValueError(f"input does not match its sealed digest: {path.name}")
    return payload.decode("ascii")


def key(row_id, arm=None, *, version=1):
    base = f"violet-vltl-composite-v{version}\0{row_id}"
    return digest((base if arm is None else f"{base}\0{arm}").encode())


def catalog(path):
    actions, items = defaultdict(set), defaultdict(set)
    locations = []
    for line in checked_text(path, LEXICON).splitlines():
        match line.split("\t"):
            case ["A", action, _, alias]:
                actions[action].add(alias)
            case ["I", item, alias]:
                items[item].add(alias)
            case ["L", location]:
                locations.append(location)
            case _:
                raise ValueError("unrecognized sealed catalog record")
    atoms = ["idle", "get_help"]
    atoms.extend(f"{action}({item})" for action in ("search", "pickup") for item in items)
    atoms.extend(f"deliver({item},{location})" for item in items for location in locations)
    if len(atoms) != 322:
        raise ValueError("invalid canonical warehouse atom inventory")
    lines = ["Warehouse catalog", "Actions and aliases:"]
    lines.extend(f"{name}: {', '.join(sorted(actions[name]))}" for name in sorted(actions))
    lines.append("Items and aliases:")
    lines.extend(f"{name}: {', '.join(sorted(items[name]))}" for name in sorted(items))
    lines.append(f"Locations: {', '.join(sorted(locations))}")
    return "\n".join(lines) + "\n", sorted(atoms)


def grouped_scan(scan_path):
    matches = defaultdict(list)
    for line in checked_text(scan_path, SCAN).splitlines():
        ident, start, end, values = line.split("\t")
        matches[ident].append((int(start), int(end), tuple(values.split("|"))))
    return matches


def render(tokens, mentions):
    roles = {}
    marked = []
    end_previous = 0
    for start, end, candidates in mentions:
        if not end_previous <= start < end <= len(tokens) or not candidates:
            raise ValueError("invalid sealed scan interval")
        role = roles.setdefault(candidates, f"prop_{len(roles) + 1}")
        marked.extend(tokens[end_previous:start])
        punctuation = re.search(r"[.,;:!?]+$", tokens[end - 1])
        marked.append(role + (punctuation.group() if punctuation else ""))
        end_previous = end
    marked.extend(tokens[end_previous:])
    if not 1 <= len(roles) <= 3:
        raise ValueError("unexpected catalog role count")
    if any(len(values) > 1 for values in roles):
        stratum = "ambiguous"
    elif len(mentions) > len(roles):
        stratum = "repeat"
    else:
        stratum = ("single", "two", "three")[len(roles) - 1]
    suffix = "\nRole-marked view: " + " ".join(marked)
    suffix += "".join(f"\n{role} candidates: {' | '.join(values)}" for values, role in roles.items())
    return stratum, suffix


def prepare(args):
    output = args.output.resolve(strict=True)
    catalogue, atoms = catalog(args.lexicon)
    prior_observations = {tuple(row["sentence"]) for _, row in selected(args.warehouse)}
    scans = grouped_scan(args.scan)
    roster = rows_from(args.warehouse)
    fresh = args.previous_plan is not None
    version = 2 if fresh else 1
    if fresh:
        previous = json.loads(checked_text(args.previous_plan, PRIOR_PLAN))
        previous_ids = {entry["row"] for entry in previous}
        prior_observations.update(tuple(row["sentence"]) for row in roster.values() if row["id"] in previous_ids)
    counts = (FRESH_COUNTS if fresh else COUNTS).copy()
    chosen = set()
    requests, plans = [], []
    for opaque, row in sorted(roster.items(), key=lambda value: key(value[1]["id"], version=version)):
        tokens = tuple(row["sentence"])
        if tokens in prior_observations or tokens in chosen:
            continue
        stratum, extra = render(tokens, scans[opaque])
        if not counts[stratum]:
            continue
        counts[stratum] -= 1
        arms = reversed(ARMS) if fresh and len(chosen) % 2 else ARMS
        chosen.add(tokens)
        common = (FRESH_PREFACE if fresh else PREFACE) + catalogue + "Instruction: " + " ".join(tokens)
        for arm in arms:
            public = key(row["id"], arm, version=version)[:24]
            requests.append({"id": public, "prompt": common + (extra if arm == "composed" else "")})
            plans.append({"id": public, "row": row["id"], "arm": arm, "stratum": stratum})
    if any(counts.values()) or len(requests) != (48 if fresh else 16):
        raise ValueError("eligible cohort cannot fill the registered strata")
    path = output / "requests.jsonl"
    write(path, "".join(map(wire, requests)))
    write(output / "plans.json", wire(plans))
    write(output / "canonical-atoms.tsv", "".join(f"{atom}\n" for atom in atoms))
    suffix = "_v2" if fresh else ""
    kind = "vltl_composite" + suffix
    manifest = {
        "revision": 1, "study": "X-13", "lane": "warehouse-composition" + suffix.replace("_", "-"), "input_kind": kind,
        "model": "gpt-6-luna", "reasoning_effort": "low", "cli_version": "codex-cli 0.167.1",
        "projection_path": str(path), "projection_sha256": digest(path.read_bytes()),
        "source_revision": args.revision, "call_count": len(requests),
        "request_byte_limit": 12_288, "response_byte_limit": 4096, "call_deadline_seconds": 90,
        "calls": [{"call_id": kind.replace("_", "-") + "-" + row["id"], "input_id": row["id"],
                   "prompt_sha256": digest(row["prompt"].encode())} for row in requests],
    }
    write(output / "luna.manifest.json", wire(manifest))
    print(digest(path.read_bytes()))


def collect(args):
    requests = read_rows(args.requests)
    hosted = json.loads(args.hosted.read_bytes())["receipts"] if args.hosted.is_file() else []
    receipts = {receipt["input_id"]: receipt for receipt in hosted}
    if len(receipts) != len(hosted) or receipts.keys() - {item["id"] for item in requests}:
        raise ValueError("unexpected hosted output roster")
    proposals, inputs = [], []
    for request in requests:
        ident = request["id"]
        receipt = receipts.get(ident)
        call_prefix = "vltl-composite-v2" if args.fresh else "vltl-composite"
        if receipt is not None and (receipt["prompt_sha256"] != digest(request["prompt"].encode())
                                    or receipt["call_id"] != f"{call_prefix}-{ident}"
                                    or receipt["model_selector"] != "gpt-6-luna" or receipt["reasoning_effort"] != "low"):
            raise ValueError("receipt does not bind the exact request and model")
        delivered = receipt is not None and receipt["status"] == "delivered"
        text = receipt["delivered_raw_text"] if delivered else ""
        if delivered:
            if digest(text.encode()) != receipt["response_sha256"]:
                raise ValueError("hosted response does not match its seal")
            body = (" ".join(token for token in WHITESPACE.split(text) if token)
                    if text.isascii() and len(text) <= 8192 else "__invalid__")
            inputs.append(f"{ident}\t{body}\n")
        proposals.append({"id": ident, "delivery": "delivered" if delivered else "unavailable", "text": text})
    write(args.proposals, "".join(map(wire, proposals)))
    write(args.gate_input, "".join(inputs))


def histories(alphabet):
    for length in range(1, 5):
        yield from product(alphabet, repeat=length)


def encode(trace, mapping):
    masks = (sum(mapping.get(atom, 0) for atom in state)
             if isinstance(state, tuple) else mapping.get(state, 0) for state in trace)
    return ",".join(map(str, masks))


def query(args):
    by_pub_id = {row["id"]: row for row in rows_from(args.warehouse).values()}
    plans = {item["id"]: item for item in json.loads(args.plans.read_bytes())}
    summaries = {}
    with args.output.open("x", encoding="ascii") as stream:
        for line in args.gates.read_text().splitlines():
            ident, status, formula, binding = line.split("\t")
            if status != "admitted":
                continue
            row = by_pub_id[plans[ident]["row"]]
            pairs = (part.split("=", 1) for part in binding.split(";"))
            proposal = {atom: PROPOSITIONS[role] for role, atom in pairs}
            reference = {action_atom(item): PROPOSITIONS[role] for role, item in row["prop_dict"].items()}
            original = " ".join(row["grounded_tl"])
            atoms = sorted(reference.keys() | proposal.keys())
            if args.all_action_subsets:
                alphabet = [state for size in range(len(atoms) + 1) for state in combinations(atoms, size)]
            else:
                alphabet = [None, *atoms]
            summaries[ident] = alphabet
            for slot, field in enumerate(("good_trace", "bad_trace")):
                masks = trace_mask(row[field], proposal)
                stream.write(f"{ident}-{slot}\t{formula}\t{masks}\n")
            for i, trace in enumerate(histories(alphabet)):
                stream.write(f"{ident}-w{i}-r\t{original}\t{encode(trace, reference)}\n")
                stream.write(f"{ident}-w{i}-p\t{formula}\t{encode(trace, proposal)}\n")
    write(args.trace_plans, wire(summaries))


def summarize(args):
    plans = json.loads(args.trace_plans.read_bytes())

    def read_bit(stream, expected):
        fields = stream.readline().removesuffix("\n").split("\t")
        if len(fields) != 2 or fields[0] != expected or fields[1] not in ("0", "1"):
            raise ValueError("native trace tape differs from the query roster")
        return int(fields[1])

    results = {}
    with args.predictions.open("r", encoding="ascii") as stream:
        for ident, alphabet in plans.items():
            summary = {"source_pair": [read_bit(stream, f"{ident}-{i}") for i in range(2)],
                       "tested": 0, "first_difference": None, "reference_bit": None, "proposal_bit": None}
            for i, trace in enumerate(histories(alphabet)):
                ref = read_bit(stream, f"{ident}-w{i}-r")
                proposal = read_bit(stream, f"{ident}-w{i}-p")
                summary["tested"] += 1
                if ref != proposal and summary["first_difference"] is None:
                    summary.update(first_difference=trace, reference_bit=ref, proposal_bit=proposal)
            results[ident] = summary
        if stream.read(1):
            raise ValueError("native trace tape has trailing records")
    write(args.output, wire(results))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="phase", required=True)
    for run, fields in ((prepare, ("warehouse", "lexicon", "scan", "output", "revision")),
                        (collect, ("requests", "hosted", "proposals", "gate_input")),
                        (query, ("warehouse", "plans", "gates", "output", "trace_plans")),
                        (summarize, ("trace_plans", "predictions", "output"))):
        mode = modes.add_parser(run.__name__)
        mode.set_defaults(run=run)
        for name in fields:
            mode.add_argument(name, type=str if name == "revision" else Path)
        if run is query:
            mode.add_argument("--all-action-subsets", action="store_true")
        if run is prepare:
            mode.add_argument("--previous-plan", type=Path)
        if run is collect:
            mode.add_argument("--fresh", action="store_true")
    args = parser.parse_args()
    args.run(args)
