#!/usr/bin/env python3
"""Stage the selected MultiPL-E Rust prompts and separate original test tails."""

import argparse
import hashlib
import json
from pathlib import Path

import pyarrow.parquet as parquet


DATASET_SHA = "92dba15e4da4deb4dbae5e15ce1712c95ec5a63c3ead69886271470309d9d314"
EXPECTED = [
    "HumanEval_1_separate_paren_groups",
    "HumanEval_2_truncate_number",
    "HumanEval_3_below_zero",
    "HumanEval_4_mean_absolute_deviation",
]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def stage(source, destination):
    if digest(source.read_bytes()) != DATASET_SHA:
        raise ValueError("unexpected MultiPL-E source digest")
    rows = parquet.read_table(source).to_pylist()
    originals = {}
    for row in rows:
        suite, number, _ = row["name"].split("_", 2)
        if suite != "HumanEval" or row["language"] != "rs" or int(number) in originals:
            raise ValueError(f"unexpected record or duplicate original ID: {row['name']}")
        originals[int(number)] = row
    run_ids = sorted(originals.keys() - {0})[:4]
    if len(originals) != 156 or 0 not in originals or [originals[i]["name"] for i in run_ids] != EXPECTED:
        raise ValueError("unexpected eligible universe or selected task IDs")
    destination.mkdir(mode=0o700)
    candidate = destination / "candidate"
    grader = destination / "grader"
    candidate.mkdir()
    grader.mkdir(mode=0o700)
    manifest = []
    for number in run_ids:
        row = originals[number]
        prompt = row["prompt"].encode()
        tests = row["tests"].encode()
        (candidate / f"{row['name']}.rs").write_bytes(prompt)
        (grader / f"{row['name']}.tests").write_bytes(tests)
        manifest.append({
            "id": row["name"],
            "number": number,
            "prompt_sha256": digest(prompt),
            "tests_sha256": digest(tests),
        })
    return {
        "dataset_sha256": DATASET_SHA,
        "original_rust_tasks": len(originals),
        "excluded_id": 0,
        "eligible_tasks": len(originals) - 1,
        "selection": manifest,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("parquet", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    print(json.dumps(stage(args.parquet, args.destination), indent=2))
