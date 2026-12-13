"""Freeze public test cases disjoint from the previous X-26 experiment."""
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import sys

import numpy as np

HERE = Path(__file__).resolve().parent
PUZZLES = HERE.parents[1] / "intelligence-modules/puzzles"
sys.path.insert(0, str(PUZZLES))

from cases import graph_rows, hard_rows, sha, sudoku_rows, unique_rows, write_rows


def read(path):
    return json.loads(path.read_text())


def rows(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def board_key(board):
    return json.dumps(board, sort_keys=True, separators=(",", ":"))


def select_native(previous, out, task, reader, count):
    past = rows(previous / f"{task}.cases.jsonl")
    past_ids = {item["id"] for item in past}
    seen = {board_key(item["case"]) for item in past}
    cases, keys, pairs = [], [], []
    for index, board, (good, broken) in reader(previous / "data"):
        case_id = f"{task}-{index:06}"
        key = board_key(board)
        if case_id in past_ids or key in seen:
            continue
        seen.add(key)
        position = hashlib.sha256(f"capability-atlas-structured-01/{case_id}".encode()).digest()[0] & 1
        cases.append({"id": case_id, "case": board})
        keys.append({"id": case_id, "source_row": index, "good": good, "broken": broken,
                     "choice": position})
        options = (good, broken) if position == 0 else (broken, good)
        pairs.append({"id": case_id, "case": {"kind": "energy_pair", "puzzle": board, "options": options}})
        if len(cases) == count:
            break
    if len(cases) != count:
        raise ValueError(f"{task} selected only {len(cases)}/{count}")
    write_rows(out / f"{task}.cases.jsonl", cases[:4])
    write_rows(out / f"{task}.keys.jsonl", keys[:4])
    if count > 4:
        write_rows(out / f"{task}.cram.pairs.jsonl", rows(previous / f"{task}.pairs.jsonl") + pairs)
        write_rows(out / f"{task}.cram.keys.jsonl", rows(previous / f"{task}.keys.jsonl") + keys)
    return {"fresh_ids": [row["id"] for row in cases], "previous_ids": [row["id"] for row in past]}


def select_pencil(previous, out, want):
    built = previous / "pp-built"
    metadata = read(built / "test/dataset.json")
    identifiers = read(built / "identifiers.json")
    if ((metadata["vocab_size"], metadata["seq_len"], metadata["num_puzzle_identifiers"]) != (439, 100, 7)
            or len(read(built / "vocab.json")) != 438):
        raise ValueError("wrong PPBench tokenizer or metadata")
    selection = read(previous / "pencil-selection.json")
    if sha(built / "vocab.json") != selection["vocab_sha256"]:
        raise ValueError("wrong PPBench vocabulary hash")
    for part in ("cases", "keys"):
        if sha(previous / f"pencil.{part}.jsonl") != selection[f"{part}_sha256"]:
            raise ValueError(f"previous PPBench {part} hash mismatch")
    previous_cases = rows(previous / "pencil.cases.jsonl")
    past_ids = {item["id"] for item in previous_cases}
    seen = {board_key(item["case"]) for item in previous_cases}
    test, offsets, per_type = {}, defaultdict(int), set()
    hits = set()
    cases, keys = [], []
    extract = previous / "pp-work/ext_gold.jsonl"
    for record in rows(extract):
        if not record.get("complete"):
            continue
        pid, index = record["pid"], record["i"]
        if pid not in test:
            test[pid] = [np.load(built / f"test/gold_{pid}__{kind}.npy", allow_pickle=False)
                         for kind in ("inputs", "labels", "puzzle_identifiers")]
        per_type.add(pid)
        inputs, labels, names = test[pid]
        offset = offsets[pid]
        offsets[pid] += 1
        tokens, expected = inputs[offset].tolist(), labels[offset].tolist()
        identifier = int(names[offset])
        if identifiers[identifier] != pid:
            raise ValueError("PPBench tokenizer and replayed record disagree")
        if tokens == expected:
            raise ValueError("PPBench row has no graded move")
        board = {"kind": "pencil_tokens", "puzzle_id": identifier, "tokens": tokens}
        case_id = f"pencil-{index:06}"
        if case_id in past_ids:
            hits.add(case_id)
            if board_key(board) not in seen:
                raise ValueError("prior PPBench inputs changed")
            continue
        if board_key(board) in seen:
            continue
        if hits != past_ids:
            raise ValueError("PPBench prior slice is not an ordered prefix")
        seen.add(board_key(board))
        cases.append({"id": case_id, "case": board})
        keys.append({"id": case_id, "source_row": index, "puzzle_type": pid,
                     "good": {"kind": "pencil_solution", "tokens": expected}})
        if len(cases) == want:
            break
    if len(cases) != want:
        raise ValueError(f"pencil selected only {len(cases)}/{want}")
    write_rows(out / "pencil.cases.jsonl", cases)
    write_rows(out / "pencil.keys.jsonl", keys)
    source_paths = [extract, built / "test/dataset.json", built / "identifiers.json", built / "vocab.json"]
    source_paths += [built / f"test/gold_{pid}__{kind}.npy" for pid in per_type
                     for kind in ("inputs", "labels", "puzzle_identifiers")]
    return {"fresh_ids": [row["id"] for row in cases],
            "previous_ids": [row["id"] for row in previous_cases],
            "previous_selection": selection,
            "replay_sha256": {str(path.relative_to(previous)): sha(path) for path in sorted(source_paths)}}


def stage(previous, out):
    out.mkdir(mode=0o700)
    selection = read(previous / "selection.json")
    for filename, details in selection["sources"].items():
        if sha(previous / "data" / filename) != details["sha256"]:
            raise ValueError(f"public source hash mismatch for {filename}")
    native = {}
    for task, reader, count in (("sudoku", sudoku_rows, 16), ("graph", graph_rows, 16),
                                ("maze_hard", hard_rows, 4), ("maze_unique", unique_rows, 16)):
        native[task] = select_native(previous, out, task, reader, count)
    manifest = {"archived_selection_sha256": sha(previous / "selection.json"),
                "archived_pencil_selection_sha256": sha(previous / "pencil-selection.json"),
                "sources": selection["sources"], "native": native,
                "pencil": select_pencil(previous, out, 4),
                "files": {path.name: sha(path) for path in sorted(out.glob("*.jsonl"))}}
    path = out / "fixture.json"
    with path.open("x") as stream:
        json.dump(manifest, stream, indent=2)
        stream.write("\n")
    path.chmod(0o400)


if __name__ == "__main__":
    stage(*map(Path, sys.argv[1:]))
