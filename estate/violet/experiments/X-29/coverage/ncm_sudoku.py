#!/usr/bin/env python3
"""Run the pinned NCM Medium and Hard Sudoku development comparisons."""

import argparse
from hashlib import file_digest, sha1
import json
from pathlib import Path
import pickle
import subprocess
import sys
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[3]
NCM = ROOT / "experiments/intelligence-modules/ncm"
EVALUATOR = NCM.parent / "evaluation"
sys.path.insert(0, str(NCM))
from sandbox import DEFAULT_REGISTRY, DEFAULT_RUNTIME, NCM_REVISION, PUBLIC_REVISION, isolated_command

DATA_REVISION = "6580ba41a4b0a976dde876fbe84d25327617b0e6"
SOLUTIONS = "b52de75f5e4642adca58b18967bcd4bbcafa699c61b21ac33ee0fd7389e0d576"
PINS = {
    "hard": {
        "generator.pt": "9e0bfe44abc1ca3930b7a63cd56cd0b9564b95e29edfe12dd0903207b89df8b8",
        "tokenizer.pt": "3bc6aecad8e15820f9d9bb09750e3c59bdf91ca953f1f11dbd109aaed1d80c0b",
        "config.yaml": "c21f90e1eb874b09dbefed466c5292bdac756752",
        "puzzles.pickle": "dd7b6763e5594094a1366ac8423f87fc9431056721c61df52ce3490023f17d5e",
        "solutions.pickle": SOLUTIONS,
    },
    "medium": {
        "generator.pt": "8336b53fa3dcbddd9375374b8b7409feba2c2ae3b5a1fc5167ecd7852b26ae17",
        "tokenizer.pt": "aca5523a0c477a6f142bfd6c2ba157353c01b1e3f072bb0f75e34b3b75ebc211",
        "config.yaml": "02bd6dd8ef5f7dcbe15206fef163d4d880fd9fc6",
        "puzzles.pickle": "d49cd2b380bdce748b10a7f0847637b5e160bd107b67f91dca93670b15190871",
        "solutions.pickle": SOLUTIONS,
    },
}


def digest(path):
    with path.open("rb") as source:
        return file_digest(source, "sha256").hexdigest()


def write_json(path, payload):
    path.write_text(json.dumps(payload, indent=2) + "\n")


def project(inputs, output, difficulty):
    weights = inputs / "ncm-weights" / difficulty
    data = inputs / "ncm-data" / difficulty
    verified = {}
    for name, expected in PINS[difficulty].items():
        path = (data if name.endswith(".pickle") else weights) / name
        actual = digest(path)
        if name == "config.yaml":
            content = path.read_bytes()
            upstream_digest = sha1(f"blob {len(content)}\0".encode() + content).hexdigest()
        else:
            upstream_digest = actual
        if upstream_digest != expected:
            raise ValueError(f"upstream pin mismatch for {path}")
        verified[name] = {"bytes": path.stat().st_size, "sha256": actual}
    cases = output / "cases.jsonl"
    boards = pickle.loads((data / "puzzles.pickle").read_bytes())[16:24]
    solutions = pickle.loads((data / "solutions.pickle").read_bytes())[16:24]
    assert len(boards) == len(solutions) == 8
    with cases.open("x") as stream:
        for row, board in enumerate(boards, start=16):
            assert len(board) == 91 and board[0] == board[-1] == 11
            assert all(board[10 * j] == 10 for j in range(1, 9))
            cells = "".join(str(value) for value in board if value not in (10, 11))
            assert len(cells) == 81 and cells.isascii() and cells.isdigit()
            record = {"id": f"sudoku-{difficulty}-{row:04d}", "case": {"kind": "sudoku_board", "cells": cells}}
            stream.write(json.dumps(record, separators=(",", ":")) + "\n")
    references = output / "references.pickle"
    with references.open("xb") as stream:
        pickle.dump(solutions, stream, protocol=4)
    return weights, cases, references, verified


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("difficulty", choices=sorted(PINS))
    parser.add_argument("inputs", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("control", type=Path)
    args = parser.parse_args()
    args.output.mkdir(mode=0o700)
    weights, cases, references, verified = project(args.inputs, args.output, args.difficulty)
    registry = args.output / "registry"
    mount = registry / "baselines/ncm-sudoku-easy" / PUBLIC_REVISION / "sudoku/easy"
    mount.parent.mkdir(parents=True)
    mount.symlink_to(weights, target_is_directory=True)
    for name in ("implementations", "runtime"):
        (registry / name).symlink_to(DEFAULT_REGISTRY / name, target_is_directory=True)
    source = DEFAULT_REGISTRY / "implementations/HazyResearch/ncm" / NCM_REVISION
    assert subprocess.check_output(["git", "-C", source, "rev-parse", "HEAD"], text=True).strip() == NCM_REVISION
    subprocess.run(["git", "-C", source, "diff", "--exit-code", "HEAD", "--",
                    "models", "tokenization", "utils", "config/eval", "scripts/eval_shard.py"], check=True)
    native = args.output / "native"
    config = SimpleNamespace(registry=registry, runtime=DEFAULT_RUNTIME, model="sudoku", mode="adapter",
                             cases=cases, output_directory=native, timeout=90, threads=4, batch_size=8)
    command = isolated_command(config)
    command += ["--sudoku-difficulty", args.difficulty]
    write_json(args.output / "inputs.json", {
        "source_revision": NCM_REVISION, "weights_revision": PUBLIC_REVISION,
        "data_revision": DATA_REVISION, "difficulty": args.difficulty, "files": verified,
        "candidate_cases_sha256": digest(cases), "reference_sha256": digest(references),
        "scorer_sha256": digest(EVALUATOR / "score_sudoku.py"),
        "control_source_sha256": digest(EVALUATOR / "sudoku_control.rs"),
        "control_build_sha256": digest(args.control),
        "adapter_sha256": {name: digest(NCM / name) for name in ("predict.py", "inference.py", "sandbox.py")},
        "command": command,
    })
    subprocess.run(command, env={}, stdin=subprocess.DEVNULL, check=True)
    exact = args.output / "control.jsonl"
    with cases.open("rb") as read, exact.open("xb") as write:
        subprocess.run([args.control], stdin=read, stdout=write, check=True)
    for name, predictions in (("native", native / "predictions.jsonl"), ("control", exact)):
        subprocess.run([sys.executable, "-B", EVALUATOR / "score_sudoku.py",
                        "--inputs", cases, "--solutions", references, "--predictions", predictions,
                        "--output", args.output / f"{name}-score.json"], check=True)
    write_json(args.output / "outputs.json", {
        str(path.relative_to(args.output)): digest(path)
        for path in (args.output / "native-score.json", args.output / "control-score.json",
                     native / "predictions.jsonl", native / "trace.jsonl", exact)
    })


if __name__ == "__main__":
    main()
