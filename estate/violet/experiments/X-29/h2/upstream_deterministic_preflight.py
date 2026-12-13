"""Check whether author deterministic mode fills the two random-mode rung-3 gaps."""

from collections import Counter
import json
from pathlib import Path
import sys
from unittest.mock import patch

from causalbenchmark import generator
from causalbenchmark.graphs.builders import DeterministicMechanismBuilder
from causalbenchmark.queries import create_query
from causalbenchmark.verbal.story import _node_corrections

from upstream_fresh import story

SEED = 28112026
ALLOWED = ("IV", "collision")


def support(topology):
    village = f"public-det-{topology.lower()}"
    names = {"X": "xaff", "Y": "yaff", "Z": "zaff", "W": "waff"}
    raw = story(f"det-{topology}", names)
    for variable, role in _node_corrections[topology].items():
        if variable != role:
            raw.update({f"{variable}{name[len(role):]}": value
                        for name, value in raw.copy().items() if name.startswith(role)})

    def resolve(requested):
        if requested != village:
            raise ValueError("unexpected public diagnostic story identity")
        return raw.copy()

    with patch.object(generator, "load_story", resolve):
        records = list(generator.generate_questions(
            village, DeterministicMechanismBuilder(seed=SEED), None,
            [create_query("det-counterfactual")], spec_limit=2,
            include_reasoning=False, seed=SEED, pbar=False,
        ))
    if any(row["meta"]["rung"] != 3 or row["meta"]["graph_id"] != f"det-{topology}" for row in records):
        raise ValueError("unexpected query or topology emitted by original generator")
    return {"topology": topology, "registered_outcome": "Y", "records": len(records),
            "answer_counts": dict(Counter(row["answer"] for row in records))}


def main():
    report = {"public_seed": SEED, "mode": "original deterministic mechanism builder and query", "coverage": []}
    for topology in ALLOWED:
        report["coverage"].append(support(topology))
    destination = Path(sys.argv[1])
    with destination.open("x") as stream:
        json.dump(report, stream, indent=2, sort_keys=True)
        stream.write("\n")
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
