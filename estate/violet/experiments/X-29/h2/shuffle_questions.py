"""Freeze an answer-free cross-background question permutation for the H2 control."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path

from run_offline import encode, requests

SALT = b"x29-h2-cross-background-question-shuffle-v1/"


def order(value):
    return sha256(SALT + value.encode()).digest()


def shuffling(rows):
    target_by_source = {}
    choices = {
        left["id"]: sorted(
            (right["id"] for right in rows
             if left["background"] != right["background"] and left["question"] != right["question"]),
            key=lambda right: order(f'{left["id"]}/{right}'),
        ) for left in rows
    }

    def put(target, visited):
        for source in choices[target]:
            if source in visited:
                continue
            visited.add(source)
            if source not in target_by_source or put(target_by_source[source], visited):
                target_by_source[source] = target
                return True
        return False

    for target in sorted(choices, key=order):
        if not put(target, set()):
            raise ValueError("cohort has no cross-background question derangement")
    return {target: source for source, target in target_by_source.items()}


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("projection", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    rows = [dict(zip(("id", "background", "given_info", "question"), (ident, *data.decode().split("\0"))))
            for ident, data in requests(args.projection)]
    if not rows:
        raise ValueError("empty cohort")
    mapping = shuffling(rows)
    question_by_id = {row["id"]: row["question"] for row in rows}
    args.output.mkdir(mode=0o700)
    payload = b"".join(encode({**row, "question": question_by_id[mapping[row["id"]]]}) for row in rows)
    results = {
        "input_sha256": sha256(args.projection.read_bytes()).hexdigest(),
        "shuffled_projection_sha256": sha256(payload).hexdigest(),
        "rows": len(rows), "question_source_mappings_sha256": sha256(encode(mapping)).hexdigest(),
    }
    (args.output / "input.jsonl").write_bytes(payload)
    (args.output / "shuffle.json").write_bytes(encode(results))
    print(json.dumps(results, sort_keys=True))


if __name__ == "__main__":
    main()
