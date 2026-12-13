"""Project the first pinned public test rows into X-26 requests and scoring references."""
import argparse
import csv
import hashlib
import json
from pathlib import Path

import numpy as np

from maze_codec import ordered_path

COUNT = 16
GRAPH_N = 8
SOURCES = {
    "sudoku.csv": ("sapientinc/sudoku-extreme", "58942f96baeb572ca3127e2a9e9c70f330783d6b", "test.csv"),
    "maze-hard.csv": ("sapientinc/maze-30x30-hard-1k", "549754de3d67eebe57b6b22c7d226b9412d55b07", "test.csv"),
    "maze-unique-inputs.npy": ("locuslab/EqR-data", "bcb7d45c157c06a054b715933557d266f5bd9d7f",
                               "maze-30x30-unique-1k/test/all__inputs.npy"),
    "maze-unique-labels.npy": ("locuslab/EqR-data", "bcb7d45c157c06a054b715933557d266f5bd9d7f",
                               "maze-30x30-unique-1k/test/all__labels.npy"),
    "graph-adjacencies.npy": ("cun-bjy/graph-coloring", "08d5f1f8791a532cfb48fac88660e285fc72d857",
                              "graph-coloring-8/test_adjacencies.npy"),
    "graph-colorings.npy": ("cun-bjy/graph-coloring", "08d5f1f8791a532cfb48fac88660e285fc72d857",
                            "graph-coloring-8/test_colorings.npy"),
}
CRAM_MAZE_SHA256 = {
    "maze-unique-inputs.npy": "c501b3f75ec018e27fd6d00534b6738ebcc555da50536909e530787d16b1ce0f",
    "maze-unique-labels.npy": "20b21168459847fb260d986394098addf7cca94becc7e682dcb358967d5993dc",
}


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def normalize(colors):
    canonical = {}
    return [canonical.setdefault(color, len(canonical)) for color in colors]


def sudoku_rows(data):
    with (data / "sudoku.csv").open(newline="") as stream:
        rows = csv.reader(stream)
        next(rows)
        for index, (_, puzzle, solution, _) in enumerate(rows):
            clues = puzzle.replace(".", "0")
            if len(clues) != 81 or len(solution) != 81 or "0" not in clues:
                continue
            i = clues.index("0")
            bad = solution[:i] + str(int(solution[i]) % 9 + 1) + solution[i + 1:]
            yield index, {"kind": "sudoku_board", "cells": clues}, (
                {"kind": "sudoku_solution", "cells": solution},
                {"kind": "sudoku_solution", "cells": bad},
            )


def graph_rows(data):
    matrices = np.load(data / "graph-adjacencies.npy", allow_pickle=False)
    colorings = np.load(data / "graph-colorings.npy", allow_pickle=False)
    seen = set()
    for index, (adj, solution) in enumerate(zip(matrices, colorings, strict=True)):
        assert adj.shape == (GRAPH_N, GRAPH_N) and np.array_equal(adj, adj.T)
        edges = [[u, v] for u in range(GRAPH_N) for v in range(u + 1, GRAPH_N) if adj[u, v]]
        key = tuple(map(tuple, edges))
        if not edges or key in seen:
            continue
        seen.add(key)
        colors = solution.tolist()
        assert colors == normalize(colors)
        bad = colors.copy()
        u, v = edges[0]
        bad[v] = bad[u]
        yield index, {"kind": "graph_coloring", "node_count": GRAPH_N, "color_count": 3, "edges": edges}, (
            {"kind": "coloring_solution", "colors": colors},
            {"kind": "coloring_solution", "colors": normalize(bad)},
        )


def maze_rows(rows):
    for index, (puzzle, solution) in enumerate(rows):
        assert len(puzzle) == len(solution) == 900
        assert set(puzzle) <= {"#", " ", "S", "G"} and set(solution) <= {"#", " ", "S", "G", "o"}
        assert puzzle.count("S") == puzzle.count("G") == 1
        start, end = puzzle.index("S"), puzzle.index("G")
        walls = [c == "#" for c in puzzle]
        marked = {i for i, c in enumerate(solution) if c == "o"} | {start, end}
        path = ordered_path(marked, start, end, 30, 30)
        if path is None or len(path) < 3:
            continue
        mid = len(path) // 2
        yield index, {"kind": "maze_path", "height": 30, "width": 30, "start": start,
                      "end": end, "walls": walls}, (
            {"kind": "path_solution", "path": path},
            {"kind": "path_solution", "path": path[:mid] + path[mid + 1:]},
        )


def hard_rows(data):
    with (data / "maze-hard.csv").open(newline="") as stream:
        rows = csv.reader(stream)
        next(rows)
        yield from maze_rows((q, a) for _, q, a, _ in rows)


def unique_rows(data):
    charset = "?# SGo"
    inputs = np.load(data / "maze-unique-inputs.npy", allow_pickle=False)
    labels = np.load(data / "maze-unique-labels.npy", allow_pickle=False)
    yield from maze_rows(("".join(charset[i] for i in q), "".join(charset[i] for i in a))
                         for q, a in zip(inputs, labels, strict=True))


def write_rows(path, rows):
    with path.open("x") as stream:
        for row in rows:
            print(json.dumps(row, separators=(",", ":")), file=stream)
    path.chmod(0o400)


def stage(data, out):
    digests = {filename: sha(data / filename) for filename in SOURCES}
    if any(digests[filename] != expected for filename, expected in CRAM_MAZE_SHA256.items()):
        raise ValueError("Maze-Unique data disagrees with CRAM's pinned SHA-256")
    workloads = dict(sudoku=sudoku_rows, graph=graph_rows, maze_hard=hard_rows, maze_unique=unique_rows)
    selected = {}
    for name, read in workloads.items():
        cases, pairs, controls = [], [], []
        for index, puzzle, (good, broken) in read(data):
            case_id = f"{name}-{index:06}"
            position = hashlib.sha256(f"x26-puzzles-01/{case_id}".encode()).digest()[0] & 1
            cases.append({"id": case_id, "case": puzzle})
            options = (good, broken) if position == 0 else (broken, good)
            pairs.append({"id": case_id, "case": {"kind": "energy_pair", "puzzle": puzzle, "options": options}})
            controls.append({"id": case_id, "source_row": index, "good": good, "broken": broken, "choice": position})
            if len(cases) == COUNT:
                break
        if len(cases) != COUNT:
            raise ValueError(f"too few {name} cases")
        write_rows(out / f"{name}.cases.jsonl", cases)
        write_rows(out / f"{name}.pairs.jsonl", pairs)
        write_rows(out / f"{name}.keys.jsonl", controls)
        selected[name] = [row["source_row"] for row in controls]
    manifest = {filename: dict(zip(("repo", "revision", "path", "sha256"), (*source, digests[filename])))
                for filename, source in SOURCES.items()}
    with (out / "selection.json").open("x") as stream:
        json.dump({"selected_source_rows": selected, "sources": manifest}, stream, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("data", type=Path)
    cli.add_argument("out", type=Path)
    args = cli.parse_args()
    stage(args.data, args.out)
