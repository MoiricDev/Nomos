#!/usr/bin/env python3
"""Run the released NCM checkpoints on typed, source-only JSONL requests."""

import argparse
import json
import os
from pathlib import Path
import re
import sys


CASE_FIELDS = {"xsum": ("article", "text"), "tinystories": ("story_seed", "seed"),
               "sudoku": ("sudoku_board", "cells")}


def read_cases(path, model):
    kind, field = CASE_FIELDS[model]
    ids = set()
    cases = []
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            row = json.loads(line)
            if not isinstance(row, dict) or row.keys() != {"id", "case"}:
                raise ValueError("Each request must contain id and case")
            identifier, case = row["id"], row["case"]
            if not isinstance(identifier, str) or not identifier or identifier in ids:
                raise ValueError("Request IDs must be distinct nonempty strings")
            if not isinstance(case, dict) or case.keys() != {"kind", field} or case["kind"] != kind:
                raise ValueError(f"{identifier}: expected case kind {kind} and field {field}")
            value = case[field]
            if model == "xsum" and (not isinstance(value, str) or not value.strip()):
                raise ValueError(f"{identifier}: expected a nonempty article")
            if model == "tinystories" and (type(value) is not int or not -(2**63) <= value < 2**64):
                raise ValueError(f"{identifier}: seed is outside the torch.manual_seed range")
            if model == "sudoku" and (not isinstance(value, str) or not re.fullmatch(r"[0-9]{81}", value)):
                raise ValueError(f"{identifier}: expected 81 ASCII digits with zero for blank cells")
            ids.add(identifier)
            cases.append((identifier, value))
    if not cases:
        raise ValueError("Expected at least one request")
    return cases


def write_jsonl(path, rows):
    with path.open("x", encoding="utf-8") as stream:
        for row in rows:
            stream.write(json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n")


def positive_int(value):
    number = int(value)
    if number < 1:
        raise argparse.ArgumentTypeError("expected a positive integer")
    return number


def add_model_arguments(parser):
    parser.add_argument("--model", choices=CASE_FIELDS, required=True)
    parser.add_argument("--implementation", type=Path, required=True)
    parser.add_argument("--weights", type=Path, required=True, help="Directory with config.yaml and checkpoints")
    parser.add_argument("--gpt2-tokenizer", type=Path)
    parser.add_argument("--cases", type=Path, required=True)
    parser.add_argument("--threads", type=positive_int, default=4, help="PyTorch intra-op CPU threads")


def validate_model_arguments(parser, args):
    if args.model == "xsum" and args.gpt2_tokenizer is None:
        parser.error("XSum requires a pinned local --gpt2-tokenizer")


def load_model(args):
    os.environ["TORCH_FORCE_WEIGHTS_ONLY_LOAD"] = "1"
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
    from inference import Ncm

    sys.path.insert(0, str(args.implementation.resolve()))
    return Ncm(args.weights, args.gpt2_tokenizer, threads=args.threads)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_model_arguments(parser)
    parser.add_argument("--sudoku-difficulty", choices=("easy", "medium", "hard"), default="easy")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--trace", type=Path, help="Write the exact model prefixes and original token counts")
    parser.add_argument("--batch-size", type=positive_int, default=16)
    args = parser.parse_args()
    validate_model_arguments(parser, args)
    if args.model != "sudoku" and args.sudoku_difficulty != "easy":
        parser.error("--sudoku-difficulty requires the Sudoku model")

    cases = read_cases(args.cases, args.model)
    ncm = load_model(args)
    predictions, trace = ncm.predict(args.model, cases, args.batch_size,
                                     sudoku_difficulty=args.sudoku_difficulty)
    write_jsonl(args.output, predictions)
    if args.trace:
        write_jsonl(args.trace, trace)


if __name__ == "__main__":
    main()
