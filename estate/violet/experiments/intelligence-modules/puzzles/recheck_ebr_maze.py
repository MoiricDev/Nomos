"""Check Maze-Hard source projection and EBR's response to swapped option order."""
import argparse
import csv
import json
from pathlib import Path

from cases import write_rows
from run import sha


def lines(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def reconstruct(puzzle, good):
    board = ["#" if wall else " " for wall in puzzle["walls"]]
    start, end = puzzle["start"], puzzle["end"]
    board[start], board[end] = "S", "G"
    label = board.copy()
    for cell in good:
        if cell not in {start, end}:
            label[cell] = "o"
    return "".join(board), "".join(label)


def stage(puzzle_root, out):
    paired = lines(puzzle_root / "maze_hard.pairs.jsonl")
    keys = lines(puzzle_root / "maze_hard.keys.jsonl")
    checked = []
    with (puzzle_root / "data/maze-hard.csv").open(newline="") as stream:
        records = csv.reader(stream)
        next(records)
        release = {i: row[1:3] for i, row in enumerate(records) if i <= keys[-1]["source_row"]}
    for pair, key in zip(paired, keys, strict=True):
        if pair["id"] != key["id"]:
            raise ValueError("case ID and key disagree")
        row = pair["case"]
        if list(reconstruct(row["puzzle"], key["good"]["path"])) != release[key["source_row"]]:
            raise ValueError(f"case differs from source board or label: {pair['id']}")
        if row["options"][key["choice"]] != key["good"]:
            raise ValueError(f"option at valid index differs from release label: {pair['id']}")
        row["options"].reverse()
        checked.append(pair)
    write_rows(out, checked)


def energies(path):
    for line in path.read_text().splitlines():
        if line.startswith('{"engine"'):
            return json.loads(line)["energies"]
    raise ValueError(f"no native energies in {path.name}")


def compare(puzzle_root, replay):
    reference = puzzle_root / "ebr-maze_hard-2-04"
    original = energies(reference.with_suffix(".stderr"))
    reversed_options = energies(replay.with_suffix(".stderr"))
    symmetry_error = max(abs(old - swapped) for index, old in enumerate(original)
                         for swapped in (reversed_options[index ^ 1],))
    keys = lines(puzzle_root / "maze_hard.keys.jsonl")
    swapped_preds = lines(replay.with_suffix(".jsonl"))
    differences = [original[i * 2 + key["choice"]] - original[i * 2 + (key["choice"] ^ 1)]
                   for i, key in enumerate(keys)]
    reversed_wrong = sum(key["id"] == row["id"] and key["choice"] == row["prediction"]["choice"]
                         for key, row in zip(keys, swapped_preds, strict=True))
    if symmetry_error > 1e-3 or reversed_wrong != len(keys) or min(differences) <= 0:
        raise ValueError("Maze-Hard pair diagnosis did not replay")
    result = {"cases_checked_against_source_rows": len(keys), "broken_chosen_after_swap": reversed_wrong,
              "minimum_valid_minus_broken_energy": min(differences), "maximum_valid_minus_broken_energy": max(differences),
              "maximum_energy_difference_under_permutation": symmetry_error,
              "original_predictions_sha256": sha(reference.with_suffix(".jsonl")),
              "swapped_predictions_sha256": sha(replay.with_suffix(".jsonl"))}
    with replay.with_suffix(".audit.json").open("x") as stream:
        print(json.dumps(result, indent=2), file=stream)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("mode", choices=("stage", "compare"))
    cli.add_argument("root", type=Path)
    cli.add_argument("path", type=Path)
    args = cli.parse_args()
    {"stage": stage, "compare": compare}[args.mode](args.root, args.path)
