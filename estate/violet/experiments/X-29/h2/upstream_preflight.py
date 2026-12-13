"""Verify the original CLadder generator can construct a public smoke cohort."""

from collections import Counter
from hashlib import sha256
from importlib.metadata import version
import json
from pathlib import Path
import sys

from causalbenchmark.generator import generate_questions
from causalbenchmark.graphs.builders import RandomBuilder
from causalbenchmark.queries import create_query

QUERIES = ("marginal", "correlation", "exp_away", "backadj", "collider_bias", "ate", "ett", "nde", "nie")
SEED = 28112026


def main():
    output = Path(sys.argv[1])
    records = list(generate_questions(
        "nonsense0", RandomBuilder(seed=SEED), None,
        [create_query(kind) for kind in QUERIES], spec_limit=1,
        include_reasoning=False, seed=SEED, pbar=False,
    ))
    if not records or any("meta" not in record for record in records):
        raise ValueError("original CLadder generator emitted no usable records")
    graph_rung = Counter(f'{row["meta"]["graph_id"]}:rung-{row["meta"]["rung"]}' for row in records)
    digest = sha256(json.dumps(records, sort_keys=True).encode()).hexdigest()
    report = {"public_seed": SEED, "records": len(records), "graph_rung": dict(graph_rung),
              "generation_sha256": digest, "queries": QUERIES,
              "runtime": {name: version(name) for name in ("pomegranate", "numpy", "pandas", "omnifig", "omnibelt", "omniply")}}
    with output.open("x") as stream:
        json.dump(report, stream, indent=2, sort_keys=True)
        stream.write("\n")
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
