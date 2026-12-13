"""Rebuild the ARC Prize TRM task index with Samsung's released converter."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np


def collect_labels(builder, config):
    identifiers = {}
    convert_puzzle = builder.convert_single_arc_puzzle

    def collect_one(_results, name, puzzle, count, destination):
        scratch = {}
        convert_puzzle(scratch, name, puzzle, count, destination)
        for split, subsets in scratch.items():
            for subset, groups in subsets.items():
                target = identifiers.setdefault(split, {}).setdefault(subset, [])
                for group in groups:
                    target.extend(variant.id for variant in group)

    builder.convert_single_arc_puzzle = collect_one
    try:
        np.random.seed(config.seed)
        _, test_puzzles = builder.load_puzzles_arcagi(config)
    finally:
        builder.convert_single_arc_puzzle = convert_puzzle
    return identifiers, test_puzzles


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--expected-rows", type=int, default=876406)
    args = parser.parse_args()

    from dataset import build_arc_dataset as builder

    config = builder.DataProcessConfig(
        input_file_prefix=str(args.input / "arc-agi"),
        output_dir=str(args.output),
        subsets=["training", "evaluation", "concept"],
        test_set_name="evaluation",
    )
    groups, puzzles = collect_labels(builder, config)
    mapping = {"<blank>": 0}
    for subsets in groups.values():
        for labels in subsets.values():
            for label in labels:
                mapping.setdefault(label, len(mapping))

    ordered = list(mapping)
    args.output.mkdir(parents=True, exist_ok=True)
    mapping_path = args.output / "identifiers.json"
    mapping_path.write_text(json.dumps(ordered, separators=(",", ":")) + "\n")
    count_matches = len(mapping) == args.expected_rows
    facts = {
        "protocol": "arc-prize-trm-arc1-published-index-reconstruction",
        "index_rows": len(mapping),
        "expected_rows": args.expected_rows,
        "row_count_matches": count_matches,
        "mapping_sha256": hashlib.sha256(mapping_path.read_bytes()).hexdigest(),
        "public_evaluation_count": len(puzzles),
        "public_evaluation_single_output_count": sum(
            len(puzzle["test"]) == 1 for puzzle in puzzles.values()
        ),
        "preparation_config": config.model_dump(),
        "numpy": np.__version__,
        "reference_ids": {
            task: mapping[task]
            for task in sorted(puzzles)
            if task in mapping and len(puzzles[task]["test"]) == 1
        },
    }
    (args.output / "result.json").write_text(json.dumps(facts, indent=2) + "\n")
    if not count_matches:
        raise SystemExit(2)


if __name__ == "__main__":
    main()
