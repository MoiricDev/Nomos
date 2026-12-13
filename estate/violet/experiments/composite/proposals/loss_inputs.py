"""Project two independently graded losses onto public requests and frozen pools."""

import argparse
from hashlib import sha256
import json
from pathlib import Path

from reselect import encode, write_new


ORIGINAL = "grammar-8-unary-512-original"
DIVERSE = "grammar-8-unary-512-diverse"


def rows(data):
    yield from map(json.loads, data.splitlines())


def project(grades_path, pivot, public_blocks, output):
    grades = grades_path.read_bytes()
    losses = [
        row["id"] for row in rows(grades)
        if row["arms"][ORIGINAL]["first"] is True and row["arms"][DIVERSE]["first"] is False
    ]
    if len(losses) != 2 or len(set(losses)) != 2:
        raise ValueError("expected two distinct independently scored losses")

    frozen = (pivot / "candidate.jsonl").read_bytes()
    identity = json.loads((pivot / "candidate-identity.json").read_bytes())
    frozen_hash = sha256(frozen).hexdigest()
    if frozen_hash != identity["candidate_sha256"]:
        raise ValueError("frozen training comparison predictions changed")
    masks = {key: row["pool"] for row in rows(frozen)
             if (key := (row["id"], row["arm"]))[0] in losses}

    public = {}
    public_hashes = []
    for block in public_blocks:
        contents = block.read_bytes()
        public_hashes.append(sha256(contents).hexdigest())
        for row in rows(contents):
            if row["id"] in losses:
                if row["id"] in public:
                    raise ValueError("duplicate public loss request")
                public[row["id"]] = row
    if public_hashes != [block["public_sha256"] for block in identity["blocks"]]:
        raise ValueError("comparison blocks differ from the frozen development inputs")

    projected = b"".join(encode({"request": public[ident], "original": masks[ident, ORIGINAL],
                                  "diverse": masks[ident, DIVERSE]}) for ident in losses)
    write_new(output / "requests.jsonl", projected)
    write_new(output / "inputs.json", encode({
        "distinct_losses": len(losses),
        "independent_results_sha256": sha256(grades).hexdigest(),
        "frozen_candidate_sha256": frozen_hash,
        "public_sha256": public_hashes,
        "requests_sha256": sha256(projected).hexdigest(),
        **{f"{arm}_fit_sha256": sha256((pivot / f"fit-{arm}" / "model.json").read_bytes()).hexdigest()
           for arm in ("original", "diverse")},
    }))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("grades", type=Path)
    parser.add_argument("pivot", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("public", nargs=2, type=Path)
    args = parser.parse_args()
    project(args.grades, args.pivot, args.public, args.output)


if __name__ == "__main__":
    main()
