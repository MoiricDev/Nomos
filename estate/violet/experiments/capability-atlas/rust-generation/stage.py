"""Freeze MultiPL-E Rust public stubs and a separate native grader projection."""

import argparse
from hashlib import sha256
import json
from pathlib import Path

import duckdb


DATASET_SHA = "92dba15e4da4deb4dbae5e15ce1712c95ec5a63c3ead69886271470309d9d314"
IDS = [
    "HumanEval_5_intersperse", "HumanEval_6_parse_nested_parens", "HumanEval_7_filter_by_substring",
    "HumanEval_8_sum_product", "HumanEval_9_rolling_max", "HumanEval_10_make_palindrome",
    "HumanEval_11_string_xor", "HumanEval_12_longest",
]


def digest(data):
    return sha256(data).hexdigest()


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, allow_nan=False) + "\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dataset", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if digest(args.dataset.read_bytes()) != DATASET_SHA:
        raise ValueError("unexpected pinned MultiPL-E bytes")
    db = duckdb.connect(config={"autoload_known_extensions": "false", "autoinstall_known_extensions": "false"})
    rows = db.execute("SELECT name, language, prompt, tests, stop_tokens FROM read_parquet(?)",
                      [str(args.dataset)]).fetchall()
    numbers = [int(row[0].split("_", 2)[1]) for row in rows]
    selected = sorted((row for row in rows if row[0] in IDS), key=lambda row: int(row[0].split("_", 2)[1]))
    if (len(rows) != 156 or len(set(numbers)) != 156 or sorted(n for n in numbers if n > 4)[:8] != list(range(5, 13))
            or [row[0] for row in selected] != IDS):
        raise ValueError("unexpected official Rust cohort")
    public, private, identities = [], [], []
    for ident, lang, prompt, tests, stops in selected:
        if lang != "rs" or not prompt.endswith("{\n") or not tests.startswith("}\n\nfn main() {\n") or stops != ["\n}"]:
            raise ValueError(f"unexpected source format: {ident}")
        public.append({"id": ident, "prompt": prompt})
        private.append({"id": ident, "tests": tests, "stop_tokens": stops})
        identities.append({"id": ident, "prompt_sha256": digest(prompt.encode()), "tests_sha256": digest(tests.encode())})
    args.output.mkdir(mode=0o700)
    (args.output / "grader").mkdir(mode=0o700)
    p, g = b"".join(map(json_bytes, public)), b"".join(map(json_bytes, private))
    (args.output / "public.jsonl").write_bytes(p)
    (args.output / "grader/private.jsonl").write_bytes(g)
    cohort = {"dataset_revision": "28441b6024e71d4a1c1c0f6bf171c935cd5a43f2", "dataset_sha256": DATASET_SHA,
              "public_sha256": digest(p), "grader_sha256": digest(g), "ordered_case_ids": IDS, "cases": identities}
    (args.output / "cohort.json").write_bytes(json_bytes(cohort))
    print(f"Staged {len(public)} pinned MultiPL-E Rust tasks")


if __name__ == "__main__":
    main()
