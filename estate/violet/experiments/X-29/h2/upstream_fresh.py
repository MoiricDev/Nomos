"""Stage fresh nonce stories through the pinned, unmodified CLadder generator."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
from unittest.mock import patch

from causalbenchmark import generator
from causalbenchmark.graphs.builders import RandomBuilder
from causalbenchmark.queries import create_query

from upstream_preflight import QUERIES

ROLES = "XYZW"


def story(topology, names):
    labels = {
        "phenomenon": [topology], "scm": {}, "meta": {"nonsense": True},
        "params": {}, "queries": {}, "variable_correspondence": "",
    }
    for role, name in names.items():
        labels[f"{role}name"] = name
        for value, state, other in ((0, f"not {name}", name), (1, name, f"not {name}")):
            prefix = f"{role}{value}"
            labels.update({
                prefix: f"is {state}", f"{prefix}_noun": state,
                f"{prefix}_sentence": f"an individual is {state}",
                f"{prefix}_wheresentence": f"those who are {state}",
                f"{prefix}_wherepartial": f"are {state}",
                f"{prefix}_sentence_condition": f"if the individual was {state} instead of {other}",
            })
    return labels


def checked_roots(path):
    topologies = set(json.loads(Path(__file__).with_name("topologies.json").read_bytes()))
    roots = json.loads(path.read_bytes())
    used_ids, used_seeds, used_names = set(), set(), set()
    for root in roots:
        if set(root) != {"id", "topology", "seed", "names"}:
            raise ValueError("invalid fresh root envelope")
        ident, topology, seed, names = (root[field] for field in ("id", "topology", "seed", "names"))
        if not isinstance(ident, str) or not re.fullmatch(r"[a-z0-9-]{8,80}", ident) or ident in used_ids:
            raise ValueError("invalid fresh scoped root identity")
        if topology not in topologies or type(seed) is not int or not 0 <= seed < 2**64 or seed in used_seeds:
            raise ValueError("invalid graph or repeated seed")
        if (set(names) != set(ROLES) or len(set(names.values())) != len(ROLES)
                or any(not re.fullmatch(r"[a-z]{4,12}", name) or name in used_names for name in names.values())):
            raise ValueError("nonfresh, malformed or colliding role labels")
        used_ids.add(ident)
        used_seeds.add(seed)
        used_names.update(names.values())
    if Counter(row["topology"] for row in roots) != {topology: 2 for topology in topologies}:
        raise ValueError("expected two separately seeded roots in each declared topology")
    return roots


def run(root):
    name = root["id"]
    labels = story(root["topology"], root["names"])
    seed = root["seed"]

    def resolve(requested):
        if requested != name:
            raise ValueError("source generator requested a story outside its assigned root")
        return labels.copy()

    # Keep all author generator, builder, query and rendering behavior. Route
    # its story lookup to the independently sealed fresh story instead of a
    # bundled public story. The returned pool contains grading-only metadata.
    with patch.object(generator, "load_story", resolve):
        return list(generator.generate_questions(
            name, RandomBuilder(seed=seed), None, [create_query(kind) for kind in QUERIES],
            spec_limit=1, include_reasoning=False, seed=seed, pbar=False,
        ))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    roots = checked_roots(args.manifest)
    counts = Counter()
    args.output.mkdir(mode=0o700)
    pool = args.output / "grade-only-pool.jsonl"
    with pool.open("xb") as stream:
        for root in roots:
            for record in run(root):
                meta = record["meta"]
                if meta["story_id"] != root["id"] or meta["graph_id"] != root["topology"]:
                    raise ValueError("source generator emitted an out-of-scope root")
                # The author's inline model export stores its public background here.
                record["background"] = meta["model"]["background"]
                if any(not isinstance(record.get(field), str) or not record[field].strip()
                       for field in ("background", "given_info", "question")):
                    raise ValueError("source generator omitted required native prose")
                counts[(root["topology"], meta["rung"])] += 1
                stream.write(json.dumps(record, sort_keys=True, allow_nan=False).encode() + b"\n")
    pool.chmod(0o400)
    receipt = {
        "manifest_sha256": sha256(args.manifest.read_bytes()).hexdigest(),
        "pool_sha256": sha256(pool.read_bytes()).hexdigest(),
        "root_count": len(roots), "scope": "fresh nonce names via the released random generator",
        "shape": {f"{topology}:rung-{rung}": counts[(topology, rung)]
                  for topology in sorted({root["topology"] for root in roots}) for rung in (1, 2, 3)},
    }
    (args.output / "generation.json").write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n")
    print(json.dumps(receipt, sort_keys=True))


if __name__ == "__main__":
    main()
