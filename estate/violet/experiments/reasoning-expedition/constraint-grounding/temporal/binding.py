"""Project publisher aliases and marked spans, then build trace verification jobs."""
from argparse import ArgumentParser
from hashlib import sha256
from itertools import groupby, product
import json
from pathlib import Path

from project import PROPOSITIONS, SOURCE, trace_mask

PINS = {
    "scenarios.yaml": "dd673ddc824b774c82c90bd1827787bb568d77c7c80bd13d664d8a613d7f4838",
    "object_names.txt": "afe3e9c13ab76f1b02d49147ce2e902c71ed4a3405a8a3123d9e9e5f414ce7c6",
    "warehouse_actions.txt": "07b8b8b58edfd4fb3d2a4e8853f51128bc89fa9c56a90e00cfbf79b0d2c2a670",
}


def digest(data):
    return sha256(data).hexdigest()


def write_lines(path, lines):
    with path.open("x", encoding="ascii") as stream:
        for line in lines:
            stream.write(line + "\n")
    print(f"{digest(path.read_bytes())}  {path.name}")


def rows_from(path):
    data = path.read_bytes()
    if digest(data) != SOURCE:
        raise ValueError("unexpected warehouse release")
    rows = {}
    for line in data.splitlines():
        item = json.loads(line)
        ident = digest(f"violet-vltl-warehouse-binding-v1\0{item['id']}".encode())[:24]
        if ident in rows:
            raise ValueError("duplicate publisher row or opaque ID collision")
        rows[ident] = item
    if len(rows) != 976:
        raise ValueError("wrong warehouse roster")
    return rows


def alias_table(text):
    result = {}
    for line in text.splitlines():
        if not line.strip():
            continue
        name, values = line.split(":", 1)
        canonical = name.strip().replace(" ", "_")
        if canonical in result:
            raise ValueError("duplicate canonical name")
        result[canonical] = [value.strip() for value in values.split(",") if value.strip()]
    return result


def lexicon(root):
    import yaml

    contents = {}
    for name, pin in PINS.items():
        raw = (root / name).read_bytes()
        if digest(raw) != pin:
            raise ValueError(f"publisher artifact does not match its pin: {name}")
        contents[name] = raw.decode("utf-8")
    warehouse = yaml.safe_load(contents["scenarios.yaml"])["warehouse"]
    action_aliases = alias_table(contents["warehouse_actions.txt"])
    items = alias_table(contents["object_names.txt"])
    locations = warehouse["locations"]
    if (warehouse["action_synonyms"] != "synonyms/warehouse_actions.txt"
            or set(action_aliases) != set(warehouse["actions"]) or len(items) != 80
            or len(action_aliases) != 5 or len(locations) != 2):
        raise ValueError("unexpected warehouse schema")
    lines = []
    parameters = ([], ["item"], ["item", "location"])
    templates = ("{verb}", "{verb} the {0}", "{verb} the {0} to the {1}")
    for action, spec in warehouse["actions"].items():
        arity = len(spec["params"])
        if spec["params"] != parameters[arity] or spec.get("nl_template", templates[arity]) != templates[arity]:
            raise ValueError("unexpected warehouse rendering rule")
        for alias in action_aliases[action]:
            lines.append(f"A\t{action}\t{arity}\t{alias}")
    for item, aliases in items.items():
        for alias in aliases:
            lines.append(f"I\t{item}\t{alias}")
    lines.extend(f"L\t{location}" for location in locations)
    if len(set(lines)) != len(lines):
        raise ValueError("duplicate vocabulary record")
    print(f"PyYAML {yaml.__version__}")
    return sorted(lines)


def prepare(args):
    lines = []
    total_roles = 0
    for ident, row in sorted(rows_from(args.warehouse).items()):
        roles = {}
        tagged = zip(row["sentence"], row["lifted_sentence_prop_ids"], strict=True)
        for tag, tokens in groupby(tagged, key=lambda token: token[1]):
            if tag == 0:
                continue
            role = f"prop_{tag}"
            segment = " ".join(token for token, _ in tokens)
            if role not in PROPOSITIONS or not segment.isascii() or any(c in segment for c in "=|\t\r\n"):
                raise ValueError("marked span does not meet the wire contract")
            roles.setdefault(role, []).append(segment)
        if not roles:
            raise ValueError("missing proposition spans")
        total_roles += len(roles)
        values = [role + "=" + "|".join(spans) for role, spans in sorted(roles.items())]
        lines.append("\t".join((ident, *values)))
    if total_roles != 1588:
        raise ValueError("wrong publisher span roster")
    write_lines(args.output / "lexicon.tsv", lexicon(args.assets))
    write_lines(args.output / "spans.tsv", lines)


def prepare_raw(args):
    lines = []
    for ident, row in sorted(rows_from(args.warehouse).items()):
        tokens = row["sentence"]
        if (not 0 < len(tokens) <= 128 or any(not token.isascii() or not any(c.isalnum() for c in token)
                                             or any(c.isspace() for c in token) for token in tokens)):
            raise ValueError("raw tokenization does not meet the scan wire contract")
        lines.append(f"{ident}\t{' '.join(tokens)}")
    write_lines(args.output, lines)


def trace_jobs(args):
    source = rows_from(args.warehouse)
    sets = {ident: {} for ident in source}
    for line in args.bindings.read_text().splitlines():
        ident, role, encoded = line.split("\t")
        if role not in PROPOSITIONS or role in sets[ident]:
            raise ValueError("unexpected binding row")
        sets[ident][role] = [] if encoded == "-" else encoded.split("|")
    if sum(map(len, sets.values())) != 1588 or not all(sets.values()):
        raise ValueError("incomplete native binding roster")
    jobs = []
    ids = set()
    for ident, role_sets in sorted(sets.items()):
        row = source[ident]
        roles = sorted(role_sets)
        formula = " ".join(row["grounded_tl"])
        for binding in product(*(role_sets[role] for role in roles)):
            if len(set(binding)) != len(binding):
                continue
            atom_to_mask = {atom: PROPOSITIONS[role] for role, atom in zip(roles, binding, strict=True)}
            tag = digest(f"violet-vltl-warehouse-binding-trace-v1\0{ident}\0{'|'.join(binding)}".encode())[:24]
            if tag in ids:
                raise ValueError("duplicate assignment or opaque ID collision")
            ids.add(tag)
            for index, label in enumerate(("good_trace", "bad_trace")):
                states = trace_mask(row[label], atom_to_mask)
                jobs.append(f"{tag}-{index}\t{formula}\t{states}")
    write_lines(args.output, jobs)


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="phase", required=True)
    for run, fields in ((prepare, ("warehouse", "assets", "output")),
                        (prepare_raw, ("warehouse", "output")),
                        (trace_jobs, ("warehouse", "bindings", "output"))):
        mode = modes.add_parser(run.__name__)
        mode.set_defaults(run=run)
        for name in fields:
            mode.add_argument(name, type=Path)
    options = parser.parse_args()
    options.run(options)
