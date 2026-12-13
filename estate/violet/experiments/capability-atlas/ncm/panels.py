#!/usr/bin/env python3
"""Freeze source-only NCM inputs and separate public references."""

import argparse
import hashlib
import json
from pathlib import Path
import pickle


SHA256 = {
    "xsum-test.parquet": "224e9dbc6fed987759c1954603b43cb280b8d475d78893779130aa707d967ed7",
    "sudoku-easy-puzzles.pickle": "403353dd5d11e49d42627aee84c7b1ceb399fda03d01f6210ce78d0e61f2b29d",
    "sudoku-easy-solutions.pickle": "b52de75f5e4642adca58b18967bcd4bbcafa699c61b21ac33ee0fd7389e0d576",
}


def write_rows(path, rows):
    with path.open("x", encoding="utf-8") as stream:
        for row in rows:
            stream.write(json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Directory holding pinned public source files")
    parser.add_argument("output", type=Path, help="Fresh directory")
    args = parser.parse_args()
    import pyarrow.parquet as pq

    for name, expected in SHA256.items():
        observed = hashlib.sha256((args.source / name).read_bytes()).hexdigest()
        if observed != expected:
            raise ValueError(f"Unexpected source digest for {name}: {observed}")
    args.output.mkdir(mode=0o700)
    sources = args.output / "cases"
    scores = args.output / "references"
    sources.mkdir(mode=0o700)
    scores.mkdir(mode=0o700)
    rows = pq.read_table(args.source / "xsum-test.parquet", columns=["id", "document", "summary"]) \
        .slice(16, 8).to_pylist()
    assert len(rows) == len({row["id"] for row in rows}) == 8
    write_rows(sources / "xsum.jsonl", (
        {"id": row["id"], "case": {"kind": "article", "text": row["document"]}} for row in rows
    ))
    write_rows(scores / "xsum.jsonl", (
        {"id": row["id"], "summary": row["summary"]} for row in rows
    ))
    write_rows(sources / "tinystories.jsonl", (
        {"id": f"seed-{seed}", "case": {"kind": "story_seed", "seed": seed}} for seed in range(101, 109)
    ))

    # These are digest-verified local copies of the public NCM dataset fixtures.
    boards = pickle.loads((args.source / "sudoku-easy-puzzles.pickle").read_bytes())[16:24]
    solutions = pickle.loads((args.source / "sudoku-easy-solutions.pickle").read_bytes())[16:24]
    assert len(boards) == len(solutions) == 8
    results = []
    for i, board in enumerate(boards, start=16):
        assert len(board) == 91 and board[0] == board[-1] == 11
        assert all(board[10 * j] == 10 for j in range(1, 9))
        cells = "".join(str(value) for value in board if value not in (10, 11))
        assert len(cells) == 81 and all("0" <= value <= "9" for value in cells)
        results.append({"id": f"sudoku-easy-{i:04d}", "case": {"kind": "sudoku_board", "cells": cells}})
    assert len({row["case"]["cells"] for row in results}) == 8
    write_rows(sources / "sudoku.jsonl", results)
    with (scores / "sudoku.pickle").open("xb") as stream:
        pickle.dump(solutions, stream, protocol=4)
    files = {str(path.relative_to(args.output)): hashlib.sha256(path.read_bytes()).hexdigest()
             for path in sorted(args.output.glob("*/*"))}
    with (args.output / "inputs.json").open("x", encoding="utf-8") as stream:
        json.dump({"source_sha256": SHA256, "panel_sha256": files}, stream, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    main()
