"""Trace one puzzle-only native call, using the same sandbox as the scored adapter."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryFile

IDS = {
    ("cram", "sudoku"): "cram/sudoku-extreme",
    ("cram", "graph"): "cram/graph-coloring",
    ("cram", "maze_unique"): "cram/maze-unique",
    ("ebr", "sudoku"): "ebr/sudoku-extreme",
    ("ebr", "graph"): "ebr/graph-coloring",
    ("ebr", "maze_hard"): "ebr/maze-hard",
    ("trm", "sudoku"): "trm/mlp-sudoku-extreme",
    ("trm", "pencil"): "trm/attention-ppbench",
    ("hrm", "maze_hard"): "hrm-maze",
}


def candidate(engine, task, depth):
    import functools

    import numpy as np
    import torch

    import native

    stages, parameters = [], {}
    torch.manual_seed(0)
    torch.set_num_threads(1)
    torch.set_num_interop_threads(1)

    def tensor(value):
        if isinstance(value, torch.Tensor):
            value = value.detach().cpu().contiguous()
            flat = torch.empty(value.numel(), dtype=value.dtype)
            flat.copy_(value.reshape(-1))
            raw = flat.view(torch.uint8).numpy()
            floating = value.float()
            size = tuple(value.shape)
            dtype = str(value.dtype)
            l2 = floating.norm().item()
            scalars = floating.tolist() if value.ndim <= 1 and value.numel() <= 2 else None
        elif isinstance(value, np.ndarray):
            raw = np.ascontiguousarray(value)
            size, dtype = value.shape, str(value.dtype)
            l2 = float(np.linalg.norm(value.astype(np.float64).reshape(-1)))
            scalars = value.tolist() if value.ndim <= 1 and value.size <= 2 else None
        else:
            return None
        info = {"shape": size, "dtype": dtype, "sha256": hashlib.sha256(raw).hexdigest(),
                "l2": l2 if math.isfinite(l2) else None}
        if scalars is not None and math.isfinite(l2):
            info["small_values"] = scalars
        return info

    def summaries(value):
        direct = tensor(value)
        if direct:
            return direct
        if isinstance(value, dict):
            values = {key: summaries(item) for key, item in value.items()}
            return {key: child for key, child in values.items() if child is not None}
        if isinstance(value, (tuple, list)):
            return [child for item in value if (child := summaries(item)) is not None]
        if hasattr(value, "__dataclass_fields__"):
            return summaries({field: getattr(value, field) for field in value.__dataclass_fields__
                              if field != "current_data"})
        return None

    def watch(owner, name, label, *, safe_args=True, safe_output=True):
        original = getattr(owner, name)

        @functools.wraps(original)
        def measured(*args, **kwargs):
            before = {"args": summaries(args), "kwargs": summaries(kwargs)} if safe_args else None
            value = original(*args, **kwargs)
            after = summaries(value) if safe_output else {"shape": tuple(value.steps.shape), "empty_carry": True}
            stages.append({"stage": label, "inputs": before, "outputs": after})
            return value

        setattr(owner, name, measured)

    def record_state(state):
        for path, value in state.items():
            summary = tensor(value)
            if summary is not None:
                parameters[path] = summary

    item = json.loads(sys.stdin.readline())
    puzzle = item["case"]
    detail = {}
    if engine == "cram":
        load = native.raw_checkpoint

        def checkpoint():
            state = load()
            record_state(state)
            return state

        native.raw_checkpoint = checkpoint
        if task == "sudoku":
            from experiments import sudoku

            watch(sudoku, "full_S", "expand_symmetric_coupling")
            watch(sudoku, "board_energy", "one_hot_pair_and_bias_energy")
            source = puzzle["cells"]
            options = [{"cells": "".join(cell if cell != "0" else str((i + k) % 9 + 1)
                                         for i, cell in enumerate(source))} for k in (0, 1)]
        elif task == "graph":
            from cram import cram_graph_coloring as graph

            equation = graph.energy_np

            def energy(state, *inputs):
                record_state({key: state[key] for key in ("W0", "D", "B")})
                return equation(state, *inputs)

            graph.energy_np = energy
            watch(graph, "assemble_np", "condition_couplings_on_adjacency")
            watch(graph, "pair_tensor_np", "expand_symmetric_coupling")
            watch(graph, "energy_np", "pair_and_bias_energy")
            options = [{"colors": [i % 3 for i in range(8)]}, {"colors": [0] * 8}]
        else:
            from cram.cram_maze import CRAMMazeFreeEnergy
            from cram import maze_unique

            watch(maze_unique, "onehot", "one_hot_path_membership")
            watch(CRAMMazeFreeEnergy, "kernel", "assemble_translational_kernel")
            watch(CRAMMazeFreeEnergy, "energy", "spatial_pair_and_free_cell_energy")
            first_open = next(i for i, wall in enumerate(puzzle["walls"])
                              if not wall and i not in {puzzle["start"], puzzle["end"]})
            options = [{"path": []}, {"path": [first_open]}]
        detail = {"ungraded_proposals": 2, "energies": native.cram(task, [{"puzzle": puzzle, "options": options}])}
    elif engine == "ebr":
        model, config, applied = native.configure_ebr(task)
        reasoner = model.model
        inner = reasoner.inner
        record_state(dict(model.named_parameters()))
        watch(inner, "input_embeddings", "embed_puzzle_tokens")
        watch(inner, "fresh_states", "initialize_latent", safe_args=False)
        watch(inner, "decode", "decode_latent")
        watch(inner, "convergence_logit", "measure_convergence")
        watch(inner.level.energy, "forward", "scalar_energy")
        watch(inner.level, "_energy_gradient", "differentiate_energy")
        watch(inner.level, "forward", "projected_descent_microstep")
        if task == "sudoku":
            inputs = native.sudoku_inputs([puzzle])
        elif task == "graph":
            inputs = [[edge + 1 for edge in row] for row in native.graph_inputs([puzzle])]
        else:
            inputs = native.maze_inputs([puzzle])
        torch.manual_seed(config.seed)
        batch = {"inputs": torch.tensor(inputs, dtype=torch.int32)}
        with torch.no_grad():
            carry = reasoner.initial_carry(batch)
            carry, output = reasoner(carry, batch)
        detail = {"ema_tensors_applied": applied, "segments": carry.steps.item(),
                  "microsteps": sum(event["stage"] == "projected_descent_microstep" for event in stages),
                  "decoded": tensor(output["logits"].argmax(-1)), "latent": tensor(carry.inner_carry.z)}
    else:
        if engine == "trm":
            from models.recursive_reasoning import trm as recursive

            reasoner = recursive.TinyRecursiveReasoningModel_ACTV1
            inner = recursive.TinyRecursiveReasoningModel_ACTV1_Inner
        else:
            from models.hrm import hrm_act_v1 as recursive

            reasoner = recursive.HierarchicalReasoningModel_ACTV1
            inner = recursive.HierarchicalReasoningModel_ACTV1_Inner
        load = reasoner.load_state_dict

        def load_state(model, state, *args, **kwargs):
            result = load(model, state, *args, **kwargs)
            record_state(model.state_dict())
            for stage in ("L_level", "H_level", "lm_head", "q_head", "embed_tokens", "puzzle_emb"):
                layer = getattr(model.inner, stage, None)
                if layer is not None:
                    watch(layer, "forward", f"inner.{stage}")
            return result

        reasoner.load_state_dict = load_state
        watch(reasoner, "initial_carry", "initialize_recursive_carry", safe_output=False)
        watch(reasoner, "forward", "outer_act_step", safe_args=False)
        watch(inner, "_input_embeddings", "embed_puzzle_and_identifier")
        watch(inner, "forward", "inner_recursive_update")
        prediction = native.recursive(engine, task, [puzzle], depth)[0]
        detail = {"outer_steps": depth, "forward_dtype": "float32", "prediction_kind": prediction["kind"],
                  "prediction_sha256": hashlib.sha256(json.dumps(prediction, sort_keys=True).encode()).hexdigest()}
    print(json.dumps({"checkpoint_id": IDS[engine, task], "case_id": item["id"],
                      "procedure": detail, "stages": stages, "parameters": parameters}, allow_nan=False))


def host(engine, task, depth, cases, out, source_revision):
    import run

    repo, implementation_revision = run.SOURCE[engine]
    source = run.REGISTRY / "implementations" / repo / implementation_revision
    argv, hashes = run.sandbox(engine, task, depth, source)
    place = argv.index("--remount-ro")
    argv[place:place] = ["--ro-bind", str(Path(__file__).resolve()), "/adapter/trace.py"]
    argv[argv.index("/adapter/native.py", argv.index("--")):] = [
        "/adapter/trace.py", "--candidate", engine, task, str(depth)]
    with cases.open("rb") as stream:
        case = stream.readline()
    with TemporaryFile() as stdout, TemporaryFile() as stderr:
        try:
            code = subprocess.run(argv, input=case, stdout=stdout, stderr=stderr, preexec_fn=run.limit_output,
                                  timeout=240, env={}).returncode
        except subprocess.TimeoutExpired:
            code = 124
        stdout.seek(0)
        stderr.seek(0)
        prediction, diagnostic = stdout.read(run.LIMIT), stderr.read(run.LIMIT)
    run.write_frozen(out.with_suffix(".stderr"), diagnostic)
    if code:
        print(diagnostic.decode(errors="replace"))
        return code
    trace = json.loads(prediction)
    if not trace["stages"] or not trace["parameters"]:
        raise ValueError("incomplete calculation trace")
    trace.update({"source_revision": source_revision, "implementation_revision": implementation_revision,
                  "checkpoint_revision": run.BUNDLE[engine].split("/")[-1],
                  "checkpoint_sha256": hashes["/weights/checkpoint"],
                  "cases_sha256": run.sha(cases), "first_case_sha256": hashlib.sha256(case).hexdigest(),
                  "adapter_sha256": hashes["/adapter/native.py"], "trace_sha256": run.sha(Path(__file__)),
                  "source_files": hashes, "isolated": True})
    run.write_frozen(out.with_suffix(".json"), (json.dumps(trace, indent=2) + "\n").encode())
    return 0


if __name__ == "__main__":
    if sys.argv[1:2] == ["--candidate"]:
        engine, task, depth = sys.argv[2:]
        candidate(engine, task, int(depth))
    else:
        cli = argparse.ArgumentParser(description=__doc__)
        cli.add_argument("engine")
        cli.add_argument("task")
        cli.add_argument("depth", type=int)
        cli.add_argument("cases", type=Path)
        cli.add_argument("out", type=Path)
        cli.add_argument("source_revision")
        args = cli.parse_args()
        raise SystemExit(host(args.engine, args.task, args.depth, args.cases, args.out, args.source_revision))
