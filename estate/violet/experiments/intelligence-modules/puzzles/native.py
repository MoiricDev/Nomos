"""Evaluate the pinned public puzzle weights on typed public requests."""
import argparse
from itertools import combinations
import json
import math
from pathlib import Path
import sys
from time import perf_counter
from types import SimpleNamespace

import numpy as np
import torch
import torch.nn.functional as F
import yaml


def graph_inputs(puzzles):
    pairs = list(combinations(range(8), 2))
    encoded = []
    for puzzle in puzzles:
        edges = set(map(tuple, puzzle["edges"]))
        encoded.append([int(edge in edges) for edge in pairs])
    return encoded


def maze_inputs(puzzles):
    inputs = []
    for puzzle in puzzles:
        row = [1 if wall else 2 for wall in puzzle["walls"]]
        row[puzzle["start"]] = 3
        row[puzzle["end"]] = 4
        inputs.append(row)
    return inputs


def maze_labels(inputs, options):
    return [[5 if i in path and token == 2 else token for i, token in enumerate(row)]
            for row, path in zip(inputs, map(lambda option: set(option["path"]), options), strict=True)]


def sudoku_inputs(puzzles):
    return [[int(cell) + 1 for cell in puzzle["cells"]] for puzzle in puzzles]


def raw_checkpoint():
    return torch.load("/weights/checkpoint", map_location="cpu", weights_only=True)


@torch.no_grad()
def cram(task, pairs):
    puzzles, solutions = expand_pairs(pairs)
    if task == "sudoku":
        from experiments.sudoku import board_energy, full_S, pair_index

        state = raw_checkpoint()
        cells = torch.tensor([[int(c) - 1 for c in solution["cells"]] for solution in solutions])
        return board_energy(full_S(state["W"], pair_index("cpu")), state["B"], cells).tolist()
    if task == "graph":
        from cram.cram_graph_coloring import energy_np

        with np.load("/weights/checkpoint", allow_pickle=False) as state:
            return energy_np(state, np.asarray(graph_inputs(puzzles)),
                             np.asarray([solution["colors"] for solution in solutions])).tolist()
    from cram.cram_maze import CRAMMazeFreeEnergy
    from cram.maze_unique import onehot

    inputs = maze_inputs(puzzles)
    labels = torch.tensor(maze_labels(inputs, solutions)).reshape(-1, 30, 30)
    board = torch.tensor(inputs).reshape(-1, 30, 30) - 1
    model = CRAMMazeFreeEnergy(window=1).eval()
    model.load_state_dict(raw_checkpoint())
    y = (labels == 5) | (board == 2) | (board == 3)
    return model.energy(onehot(y.long()), board, board == 1).tolist()


def expand_pairs(pairs):
    return ([row["puzzle"] for row in pairs for _ in row["options"]],
            [option for row in pairs for option in row["options"]])


def configure_ebr(task):
    from evaluators.common import eval_config, load_checkpoint, load_model

    device = torch.device("cpu")
    ckpt = load_checkpoint("/weights/checkpoint", map_location=device)
    config = eval_config(ckpt, device=device)
    seq, vocab = {"sudoku": (81, 11), "maze_hard": (900, 6), "graph": (28, 6)}[task]
    model, applied = load_model(ckpt, config, SimpleNamespace(seq_len=seq, vocab_size=vocab),
                                device=device, build_device=device)
    return model, config, applied


@torch.no_grad()
def ebr(task, pairs):
    from models.losses import IGNORE_LABEL_ID

    model, config, applied = configure_ebr(task)
    inner = model.model.inner
    puzzles, solutions = expand_pairs(pairs)
    if task == "sudoku":
        inputs = sudoku_inputs(puzzles)
        labels = sudoku_inputs(solutions)
    elif task == "graph":
        inputs = [[edge + 1 for edge in row] for row in graph_inputs(puzzles)]
        labels = [[color + 3 for color in solution["colors"]] + [IGNORE_LABEL_ID] * 20
                  for solution in solutions]
    else:
        inputs = maze_inputs(puzzles)
        labels = maze_labels(inputs, solutions)

    torch.manual_seed(config.seed)
    labels = torch.tensor(labels)
    inputs = torch.tensor(inputs, dtype=torch.int32)
    like = inner.empty_carry(len(pairs), device=torch.device("cpu")).z
    common = inner.fresh_states(like.shape, like).repeat_interleave(2, dim=0)
    embedded = inner.noisy_solution_init(common, labels, torch.ones(len(labels)))
    state = inner.level.normalize_descent_state(embedded)
    graded = labels != IGNORE_LABEL_ID
    if not torch.equal(inner.decode(state).argmax(-1)[graded], labels[graded]):
        raise ValueError("checkpoint's native candidate-state mapping did not reproduce the proposed labels")
    raw = inner.level.energy(state, inner.input_embeddings(inputs), inner.cos_sin())
    print(json.dumps({"ema_tensors": applied, "decoded_pair_options": len(labels)}), file=sys.stderr)
    return raw.float().reshape(len(labels), -1).sum(1).tolist()


def config_recursive(state, task, steps):
    release = yaml.safe_load(Path("/weights/config.yaml").read_text())["arch"]
    arch = {name: val for name, val in release.items() if name not in {"name", "loss"}}
    arch["forward_dtype"] = "float32"
    for name, value in {"seq_len": {"sudoku": 81, "maze_hard": 900, "pencil": 100}[task],
                        "num_puzzle_identifiers": state["inner.puzzle_emb.weights"].shape[0],
                        "batch_size": 1, "vocab_size": state["inner.embed_tokens.embedding_weight"].shape[0],
                        "halt_max_steps": steps}.items():
        arch[name] = value
    return arch


@torch.inference_mode()
def recursive(engine, task, puzzles, steps):
    if engine == "trm":
        from models.recursive_reasoning.trm import TinyRecursiveReasoningModel_ACTV1 as Reasoner
    else:
        from models.hrm.hrm_act_v1 import HierarchicalReasoningModel_ACTV1 as Reasoner

    state = raw_checkpoint()
    if "state_dict" in state:
        state = state["state_dict"]
    state = {name.removeprefix("_orig_mod.").removeprefix("model."): value for name, value in state.items()}
    arch = config_recursive(state, task, steps)
    model = Reasoner(arch).eval()
    model.load_state_dict(state, strict=True)
    inputs = {"sudoku": sudoku_inputs, "maze_hard": maze_inputs,
              "pencil": lambda boards: [board["tokens"] for board in boards]}[task](puzzles)
    identifiers = [board.get("puzzle_id", 0) for board in puzzles]
    predictions = []
    # HRM's full attention over 900 cells is kept at the same fixed board batch
    # for the two recursive depths. Single-board runs also isolate timings.
    for row, identifier in zip(inputs, identifiers, strict=True):
        batch = {"inputs": torch.tensor([row], dtype=torch.int32),
                 "puzzle_identifiers": torch.tensor([identifier], dtype=torch.int32)}
        carry = model.initial_carry(batch)
        for _ in range(steps):
            carry, output = model(carry, batch)
        if carry.steps.tolist() != [steps]:
            raise ValueError("checkpoint did not finish at requested recursion depth")
        predictions.append(output["logits"].argmax(-1)[0].tolist())
    return [decode(task, puzzle, tokens) for puzzle, tokens in zip(puzzles, predictions, strict=True)]


def decode(task, puzzle, tokens):
    if task == "sudoku":
        if all(2 <= token <= 10 for token in tokens):
            return {"kind": "sudoku_solution", "cells": "".join(str(token - 1) for token in tokens)}
    elif task == "pencil":
        return {"kind": "pencil_solution", "tokens": tokens}
    else:
        from maze_codec import ordered_path

        start, end = puzzle["start"], puzzle["end"]
        marked = {i for i, token in enumerate(tokens) if token == 5} | {start, end}
        path = ordered_path(marked, start, end, puzzle["height"], puzzle["width"])
        if path is not None:
            return {"kind": "path_solution", "path": path}
    return {"kind": "abstain", "reason": "invalid_native_output"}


def choose(values):
    if not all(math.isfinite(value) for value in values):
        raise ValueError("native model returned nonfinite energy")
    return [{"kind": "energy_pair", "choice": int(second < first)}
            for first, second in zip(values[::2], values[1::2], strict=True)]


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("engine", choices=("cram", "ebr", "trm", "hrm"))
    cli.add_argument("task")
    cli.add_argument("depth", type=int)
    args = cli.parse_args()
    torch.set_num_threads(1)
    torch.set_num_interop_threads(1)
    torch.manual_seed(0)
    started = perf_counter()
    rows = [json.loads(row) for row in sys.stdin]
    cases = [row["case"] for row in rows]
    diagnostic = {"engine": args.engine, "task": args.task, "torch": torch.__version__, "cases": len(rows)}
    if args.engine in {"cram", "ebr"}:
        energies = {"cram": cram, "ebr": ebr}[args.engine](args.task, cases)
        results = choose(energies)
        diagnostic["energies"] = energies
        diagnostic["evaluations"] = len(energies)
    else:
        results = recursive(args.engine, args.task, cases, args.depth)
        diagnostic["evaluations"] = len(rows) * args.depth
        diagnostic["recursive_compute_dtype"] = "float32"
    for row, prediction in zip(rows, results, strict=True):
        print(json.dumps({"id": row["id"], "prediction": prediction}, separators=(",", ":")))
    diagnostic["elapsed_seconds"] = perf_counter() - started
    print(json.dumps(diagnostic), file=sys.stderr)


if __name__ == "__main__":
    main()
