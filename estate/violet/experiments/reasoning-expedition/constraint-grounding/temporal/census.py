"""Project native warehouse mutation cases and bounded witness searches."""
from argparse import ArgumentParser
from collections import defaultdict
from hashlib import sha256
from itertools import combinations
import json
from pathlib import Path

from project import PROPOSITIONS, SOURCE

INPUTS = "b77980a451d1f721adaf34b56871ca077cf66eecb54680c6fc89a96f31207cf9"
OPERATORS = {"unary": ("not", "next", "finally", "globally"),
             "binary": ("and", "or", "implies", "double_implies", "until")}


def inventory(tokens):
    return tuple(sorted(set(tokens).intersection(PROPOSITIONS)))


def candidates(tokens, templates):
    names = inventory(tokens)
    for family, operators in OPERATORS.items():
        mutations = {tokens[:index] + (replacement,) + tokens[index + 1:]
                     for index, token in enumerate(tokens) if token in operators
                     for replacement in operators if replacement != token}
        for candidate in sorted(mutations):
            yield family, " ".join(candidate)
    for a, b in combinations(names, 2):
        swap = {a: b, b: a}
        yield "roles", " ".join(swap.get(token, token) for token in tokens)
    for candidate in sorted(templates[names] - {tokens}):
        yield "template", " ".join(candidate)


def native_graphs(histories, names):
    atom_mask = sum(PROPOSITIONS[name] for name in names)
    allowed = sum(1 << state for state in range(8) if state & ~atom_mask == 0)
    starts, terminals, observed_edges = 0, 0, [0] * 8
    for history in histories:
        starts |= 1 << history[0]
        terminals |= 1 << history[-1]
        for previous, following in zip(history, history[1:]):
            observed_edges[previous] |= 1 << following
    yield "open", allowed, allowed, [allowed] * 8
    yield "observed", starts, terminals, observed_edges


def file_sha(path):
    return sha256(path.read_bytes()).hexdigest()


def run(source, projection, output):
    if file_sha(source) != SOURCE or file_sha(projection) != INPUTS:
        raise ValueError("warehouse input does not match the frozen hashes")
    rows = [json.loads(line) for line in source.read_text().splitlines()]
    projected = dict(line.split("\t", 2)[::2] for line in projection.read_text().splitlines())
    templates = defaultdict(set)
    for row in rows:
        tokens = tuple(row["grounded_tl"])
        templates[inventory(tokens)].add(tokens)
    cases = []
    with (output / "pairs-input.tsv").open("x") as pairs, (output / "witness-input.tsv").open("x") as witnesses:
        for row in sorted(rows, key=lambda row: row["id"]):
            row_id, tokens = row["id"], tuple(row["grounded_tl"])
            hist_ids = sorted(sha256(f"violet-vltl-warehouse-v1\0{row_id}\0{field}".encode()).hexdigest()[:24]
                              for field in ("good_trace", "bad_trace"))
            histories = [tuple(map(int, projected[ident].split(","))) for ident in hist_ids]
            graphs = list(native_graphs(histories, inventory(tokens)))
            original = " ".join(tokens)
            for family, candidate in candidates(tokens, templates):
                ident = sha256(f"violet-vltl-census-v1\0{row_id}\0{family}\0{candidate}".encode()).hexdigest()[:24]
                cases.append({"id": ident, "row_id": row_id, "family": family, "candidate": candidate})
                for index, hist_id in enumerate(hist_ids):
                    pairs.write(f"{ident}-{index}\t{candidate}\t{projected[hist_id]}\n")
                for name, starts, terminals, edges in graphs:
                    adjacency = ",".join(map(str, edges))
                    witnesses.write(f"{ident}-{name}\t{original}\t{candidate}\t{starts}\t{terminals}\t{adjacency}\n")
    if len({case["id"] for case in cases}) != len(cases):
        raise ValueError("duplicate case identifier")
    manifest = {"source_sha256": SOURCE, "cases": cases}
    with (output / "census-manifest.json").open("x") as file:
        json.dump(manifest, file, separators=(",", ":"))
        file.write("\n")
    for name in ("pairs-input.tsv", "witness-input.tsv", "census-manifest.json"):
        print(f"{file_sha(output / name)}  {name}")
    print(f"Cases: {len(cases)}. Published templates: {sum(map(len, templates.values()))}.")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("projection", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    run(args.source, args.projection, args.output)
