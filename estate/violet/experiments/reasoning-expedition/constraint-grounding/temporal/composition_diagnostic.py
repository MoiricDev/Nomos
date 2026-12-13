"""Replay the whole-instruction drafts with exact declared atom spelling."""

from argparse import ArgumentParser
from pathlib import Path
import re

from lifted import WHITESPACE, read_rows, write


def normalize(formula, binding, allowed):
    """Replace whole canonical atoms using the draft's own distinct bindings."""
    pairs = [item.strip().split("=") for item in binding.split(";")]
    if not all(len(pair) == 2 for pair in pairs):
        return formula
    replacements = {atom: role for role, atom in
                    ((role.strip(), atom.strip()) for role, atom in pairs)
                    if role in {"prop_1", "prop_2", "prop_3"} and atom in allowed}
    if len(replacements) != len(pairs) or len(set(replacements.values())) != len(pairs):
        return formula
    atoms = "|".join(map(re.escape, sorted(replacements, key=lambda atom: (-len(atom), atom))))
    pattern = re.compile(rf"(?<![a-zA-Z0-9_-])(?:{atoms})(?![a-zA-Z0-9_-])")
    return pattern.sub(lambda match: replacements[match.group()], formula)


def project(path, gate, atoms, output):
    statuses = {line.split("\t")[0]: line.split("\t")[1]
                for line in gate.read_text(encoding="ascii").splitlines()}
    allowed = set(atoms.read_text(encoding="ascii").splitlines())
    rows = []
    for item in read_rows(path):
        ident = item["id"]
        if item["delivery"] != "delivered":
            continue
        text = item["text"]
        body = (" ".join(token for token in WHITESPACE.split(text) if token)
                if text.isascii() and len(text) <= 8192 else "__invalid__")
        if statuses[ident] == "formula" and body.count("||") == 1:
            formula, binding = body.split("||")
            body = normalize(formula, binding, allowed) + "||" + binding
        rows.append(f"{ident}\t{body}\n")
    write(output, "".join(rows))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    for name in ("proposals", "gate", "atoms", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    project(args.proposals, args.gate, args.atoms, args.output)
