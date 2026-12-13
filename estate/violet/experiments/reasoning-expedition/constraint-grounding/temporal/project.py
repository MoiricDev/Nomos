"""Project the pinned warehouse traces without passing source labels to the evaluator."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path

SOURCE = "5d03afef8441ac35464300d140d3985e852e7e098c5fa36888daa031abca786e"
PROPOSITIONS = {"prop_1": 1, "prop_2": 2, "prop_3": 4}
OPERATORS = {"(", ")", "not", "next", "finally", "globally", "until", "and", "or",
             "implies", "double_implies"}


def action_atom(item):
    action, arguments = item["action_canon"], item["args_canon"]
    if type(action) is not str or type(arguments) is not list or any(type(a) is not str for a in arguments):
        raise ValueError("invalid canonical action")
    return f"{action}({','.join(arguments)})" if arguments else action


def trace_mask(states, atoms):
    if not states:
        raise ValueError("empty released trace")
    output = []
    for state in states:
        if type(state) is not list or any(type(value) is not str for value in state):
            raise ValueError("invalid trace state")
        observed = set(state)
        output.append(str(sum(bit for atom, bit in atoms.items() if atom in observed)))
    return ",".join(output)


def project(source, output):
    data = source.read_bytes()
    if sha256(data).hexdigest() != SOURCE:
        raise ValueError("unexpected warehouse source release")
    rows = [json.loads(line) for line in data.splitlines()]
    ids = {row["id"] for row in rows}
    if len(ids) != 976 or len(rows) != len(ids) or any(type(key) is not int for key in ids):
        raise ValueError("unexpected warehouse roster")
    evaluated = []
    for row in rows:
        tokens = row["grounded_tl"]
        propositions = row["prop_dict"]
        if (not tokens or any(tok not in OPERATORS and tok not in propositions for tok in tokens)
                or not propositions or not propositions.keys() <= PROPOSITIONS.keys()):
            raise ValueError("unexpected formula or grounding")
        atoms = {}
        for prop, item in propositions.items():
            atom = action_atom(item)
            atoms[atom] = atoms.get(atom, 0) | PROPOSITIONS[prop]
        for field in ("good_trace", "bad_trace"):
            ident = sha256(f"violet-vltl-warehouse-v1\0{row['id']}\0{field}".encode()).hexdigest()[:24]
            evaluated.append((ident, " ".join(tokens), trace_mask(row[field], atoms)))
    if len({row[0] for row in evaluated}) != 1952:
        raise ValueError("duplicate projection identifier")
    payload = "".join("\t".join(row) + "\n" for row in sorted(evaluated)).encode("ascii")
    with output.open("xb") as file:
        file.write(payload)
    print(sha256(payload).hexdigest())


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    project(args.source, args.output)
