"""Project CleanUp formula and history prompts and decode their responses."""

from argparse import ArgumentParser
from collections import Counter, defaultdict
from itertools import combinations
import json
from pathlib import Path

from cleanup_arbitration import MARK
from cleanup_transfer import pairs
from lifted import digest, wire, write

DOMAIN = "violet-cleanup-compiled-proposals-v1"
ARMS = ("deck", "history")
PREFIX = "cleanup-compiled"
ROOMS = ("outside", "blue", "green", "red", "yellow")
COMMON = """Interpret the navigation instruction. An occupied room is red, blue, green, or yellow. Outside means none of those rooms.
"""
DECK = """Choose the formula that matches the instruction. Prefix F means eventually, including now. G means always from now on. ! means not. & means and. | means or. Unary operators have one operand and binary operators have two.
Return only the matching formula ID or hold if the instruction leaves the choice unresolved or no formula fits.
"""
HISTORIES = """Judge whether each listed history satisfies everything the instruction asks. The histories are independent. Each step lists the occupied room or outside. After the last step, repeat the sequence from the specified step forever.
Return one lowercase yes or no token per history, in their listed order, separated by spaces. If the instruction leaves the judgment unresolved, return hold. Return only the tokens or hold.
"""


def tag(case, purpose):
    return digest(f"{DOMAIN}\0{case}\0{purpose}".encode())


def row_table(path):
    result = {}
    for line in path.read_text(encoding="ascii").splitlines():
        ident, loop, rooms, bits = line.split("\t")
        ident, loop = int(ident), int(loop)
        rooms = rooms.split(",")
        if ident in result or not 0 <= loop < len(rooms) or set(rooms) - set(ROOMS) or set(bits) - {"0", "1"}:
            raise ValueError("malformed history row")
        result[ident] = {"id": ident, "loop": loop, "rooms": rooms, "bits": bits}
    return result


def eligible_probes(universe, basis):
    groups = defaultdict(list)
    for ident, row in universe.items():
        if ident in basis:
            continue
        rooms = row["rooms"]
        counts = Counter(rooms)
        group = (len(rooms), row["loop"], rooms[0], rooms[-1], *(counts[x] for x in ROOMS))
        groups[group].append(ident)
    return sorted((left, right) for group in groups.values() for left, right in combinations(group, 2)
                  if universe[left]["bits"] != universe[right]["bits"])


def render_history(index, row):
    return (f"\nHistory {index}: {', '.join(row['rooms'])}. "
            f"Repeat from step {row['loop'] + 1}.")


def prepare(args):
    run = args.run
    test, marked = pairs(args.test), pairs(run / "marks.tsv")
    if tuple(test) != tuple(marked) or len(test) != 24:
        raise ValueError("marked roster is incomplete or out of order")
    deck = dict(line.split("\t") for line in (run / "deck.tsv").read_text(encoding="ascii").splitlines())
    basis, universe = row_table(run / "basis.tsv"), row_table(run / "universe.tsv")
    if len(deck) != 13 or tuple(universe) != tuple(range(len(universe))) or any(
        universe[ident] != row or len(row["bits"]) != len(deck) for ident, row in basis.items()
    ):
        raise ValueError("inconsistent development deck or history indexes")
    probe_pool = eligible_probes(universe, basis)
    if not probe_pool:
        raise ValueError("no order-sensitive probe pairs")
    roster, requests = [], []
    for case, instruction in test.items():
        probes = probe_pool[int(tag(case, "probes"), 16) % len(probe_pool)]
        order = sorted((*basis, *probes), key=lambda ident: tag(case, f"order-{ident}"))
        roster.append({"case": case, "probes": [universe[index] for index in probes], "order": order})
        command = "Instruction: " + instruction + MARK + marked[case]
        prompts = {
            "deck": COMMON + DECK + command + "\nCandidate formulas:\n" +
                    "\n".join(f"{ident}: {formula}" for ident, formula in deck.items()),
            "history": COMMON + HISTORIES + command + "".join(
                render_history(i, universe[ident]) for i, ident in enumerate(order, 1)),
        }
        for arm in ARMS if len(roster) % 2 else reversed(ARMS):
            requests.append({"id": tag(case, arm)[:24], "prompt": prompts[arm]})
    write(run / "layout.json", wire(roster))
    path = run / "requests.jsonl"
    write(path, "".join(map(wire, requests)))
    manifest = {
        "revision": 1, "study": "X-13", "lane": PREFIX, "input_kind": PREFIX.replace("-", "_"),
        "model": "gpt-6-luna", "reasoning_effort": "low", "cli_version": "codex-cli 0.167.1",
        "projection_path": str(path.resolve()), "projection_sha256": digest(path.read_bytes()),
        "source_revision": args.revision, "call_count": 48, "request_byte_limit": 4096,
        "response_byte_limit": 4096, "call_deadline_seconds": 90,
        "calls": [{"call_id": f"{PREFIX}-{row['id']}", "input_id": row["id"],
                   "prompt_sha256": digest(row["prompt"].encode())} for row in requests],
    }
    write(run / "luna.manifest.json", wire(manifest))
    print(manifest["projection_sha256"])


def collect(args):
    run = args.run
    archived = json.loads(args.hosted.read_bytes())["receipts"]
    requests = {item["id"]: item["prompt"] for line in (run / "requests.jsonl").read_bytes().splitlines()
                if (item := json.loads(line))}
    receipts = {item["input_id"]: item for item in archived}
    if len(receipts) != len(archived) or receipts.keys() - requests.keys():
        raise ValueError("unexpected hosted result roster")
    delivered = {}
    responses = []
    for ident, prompt in requests.items():
        row = receipts.get(ident)
        if row is not None and (row["prompt_sha256"] != digest(prompt.encode())
            or row["call_id"] != f"{PREFIX}-{ident}" or row["model_selector"] != "gpt-6-luna"
            or row["reasoning_effort"] != "low"):
            raise ValueError("receipt does not bind the frozen request")
        text = ""
        success = row is not None and row["status"] == "delivered"
        if success:
            text = row["delivered_raw_text"]
            if digest(text.encode()) != row["response_sha256"]:
                raise ValueError("response digest mismatch")
            if text.isascii() and len(text) <= 4096:
                delivered[ident] = text.split()
        responses.append({"id": ident, "delivery": "delivered" if success else "unavailable", "text": text})
    names = [line.split("\t")[0] for line in (run / "deck.tsv").read_text(encoding="ascii").splitlines()]
    basis = row_table(run / "basis.tsv")
    codes = {"".join(row["bits"][i] for row in basis.values()): name for i, name in enumerate(names)}
    if len(codes) != len(names):
        raise ValueError("decoder has colliding truth vectors")
    choices = []
    for row in json.loads((run / "layout.json").read_bytes()):
        case, order = row["case"], row["order"]
        candidate = delivered.get(tag(case, "deck")[:24], [])
        direct = candidate[0] if len(candidate) == 1 and candidate[0] in names else "-"
        bits = delivered.get(tag(case, "history")[:24], [])
        trace, guarded, observed = "-", "-", "-"
        if len(bits) == len(order) and all(token in ("yes", "no") for token in bits):
            observed = "".join("1" if token == "yes" else "0" for token in bits)
            by_history = dict(zip(order, observed, strict=True))
            trace = codes.get("".join(by_history[ident] for ident in basis), "-")
            if trace != "-" and all(by_history[p["id"]] == p["bits"][names.index(trace)] for p in row["probes"]):
                guarded = trace
        choices.append(f"{case}\t{direct}\t{trace}\t{guarded}\t{observed}\n")
    write(run / "responses.jsonl", "".join(map(wire, responses)))
    write(run / "choices.tsv", "".join(choices))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    for action in (prepare, collect):
        cmd = commands.add_parser(action.__name__)
        cmd.set_defaults(action=action)
        cmd.add_argument("run", type=Path)
        if action is prepare:
            cmd.add_argument("test", type=Path)
            cmd.add_argument("revision")
        else:
            cmd.add_argument("hosted", type=Path)
    args = parser.parse_args()
    args.action(args)
