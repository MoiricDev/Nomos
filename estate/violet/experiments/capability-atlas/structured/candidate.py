"""Trace preregistered single-tensor edits with the pinned puzzle adapters."""
import hashlib
import json
import math
from pathlib import Path
import sys
from time import perf_counter
from types import SimpleNamespace

import numpy as np
import torch
import torch.nn.functional as F

import native


def summary(tensor):
    if isinstance(tensor, torch.Tensor):
        cpu = tensor.detach().cpu().contiguous()
        raw = cpu.reshape(-1).view(torch.uint8).numpy()
        shape, dtype, numeric = list(cpu.shape), str(cpu.dtype), cpu.float()
        norm = numeric.double().norm().item()
    else:
        raw = np.ascontiguousarray(tensor)
        shape, dtype = list(raw.shape), str(raw.dtype)
        norm = float(np.linalg.norm(raw.astype(np.float64).ravel()))
    if not math.isfinite(norm):
        raise ValueError("nonfinite stage")
    return {"shape": shape, "dtype": dtype, "sha256": hashlib.sha256(raw).hexdigest(), "l2": norm}


def describe_weight(runtime, stored, tensor):
    return {"runtime_name": runtime, "stored_name": stored, **summary(tensor)}


def compare_at_point(tensors, baseline, key, arm):
    if arm == "baseline":
        baseline[key] = tuple(tensor.detach().clone() for tensor in tensors.values())
        return {}
    return {name: {"rmse": (tensor.float() - reference.float()).square().mean().sqrt().item(),
                   "max_abs": (tensor.float() - reference.float()).abs().max().item()}
            for (name, tensor), reference in zip(tensors.items(), baseline[key], strict=True)}


def scale_for(arm):
    return {"baseline": 1, "half": 0.5, "zero": 0, "sham": 0, "restore": 1}[arm]


@torch.no_grad()
def cram(task, pairs, design):
    puzzles, options = native.expand_pairs(pairs)
    name = design["tensor"]

    if task == "sudoku":
        from experiments.sudoku import board_energy, full_S, pair_index

        state = native.raw_checkpoint()
        weight, bias = state[name], state["B"]
        options = torch.tensor([[int(cell) - 1 for cell in arg["cells"]] for arg in options])
        indices = pair_index("cpu")
        independent_zero = bias[torch.arange(81), options].sum(dim=1)

        def measure(edited):
            couplings = full_S(edited, indices)
            return board_energy(couplings, bias, options), summary(couplings)

    elif task == "graph":
        from cram.cram_graph_coloring import assemble_np, energy_np, pairs as vertex_pairs

        with np.load("/weights/checkpoint", allow_pickle=False) as checkpoint:
            state = {key: checkpoint[key] for key in ("W0", "D", "B")}
        weight = state[name]
        adjacency = np.asarray(native.graph_inputs(puzzles))
        options = np.asarray([arg["colors"] for arg in options])
        i, j = vertex_pairs(8)
        bias = np.broadcast_to(state["B"], (8, 3)).astype(np.float64)
        base = state["W0"].astype(np.float64)
        independent_zero = (bias[np.arange(8), options].sum(axis=1)
                            + base[np.arange(len(i)), options[:, i], options[:, j]].sum(axis=1))

        def measure(edited):
            changed = {**state, name: edited}
            return energy_np(changed, adjacency, options), summary(assemble_np(changed, adjacency))
    else:
        from cram.cram_maze import CRAMMazeFreeEnergy
        from cram.maze_unique import onehot

        state = native.raw_checkpoint()
        model = CRAMMazeFreeEnergy(window=1).eval()
        model.load_state_dict(state, strict=True)
        weight = state[name]
        inputs = native.maze_inputs(puzzles)
        labels = torch.tensor(native.maze_labels(inputs, options)).reshape(-1, 30, 30)
        board = torch.tensor(inputs).reshape(-1, 30, 30) - 1
        free = board == 1
        path = ((labels == 5) | (board == 2) | (board == 3)).long()
        one_hot = onehot(path)
        independent_zero = -(state["b"][path] * free).sum(dim=(1, 2))

        def measure(edited):
            model.T.copy_(edited)
            return model.energy(one_hot, board, free), summary(model.kernel())

    original = weight.clone() if isinstance(weight, torch.Tensor) else weight.copy()
    result = {}
    for arm in design["arms"]:
        if arm != "baseline":
            if isinstance(weight, torch.Tensor):
                weight.copy_(original * scale_for(arm))
            else:
                np.copyto(weight, original * scale_for(arm))
        energies, intermediate = measure(weight)
        result[arm] = {"energies": energies.tolist(), "energy_tensor": summary(energies),
                       "weight": summary(weight), "stage_tensor": intermediate}
    return {"target": describe_weight(name, name, original), "arms": result,
            "independent_zero": independent_zero.tolist()}


def evaluate_ebr(task, cases, design):
    from evaluators.common import eval_config, load_checkpoint, load_model
    from utils.checkpoint import strip_orig_mod

    device = torch.device("cpu")
    ckpt = load_checkpoint("/weights/checkpoint", map_location=device)
    config = eval_config(ckpt, device=device, halt_max_steps=max(design["depths"]))
    seq, vocab = {"sudoku": (81, 11), "maze_hard": (900, 6), "graph": (28, 6)}[task]
    model, applied = load_model(ckpt, config, SimpleNamespace(seq_len=seq, vocab_size=vocab),
                                device=device, build_device=device)
    name = design["tensor"]
    weight = model.get_parameter(name)
    source = ckpt["ema"]
    wrapper = "ema"
    if "shadow" in source:
        source = source["shadow"]
        wrapper += "/shadow"
    stored = next(key for key in source if strip_orig_mod(key) == name)
    if not torch.equal(weight, source[stored]):
        raise ValueError("runtime EBR weight does not match released EMA source")
    original = weight.detach().clone()
    reasoner = model.model
    level = reasoner.inner.level
    head = level.energy.energy_head
    gradient = level._energy_gradient
    first = {}
    grad_calls = 0

    def energy_probe(_module, args, output):
        if grad_calls:
            return
        first["head_input"] = summary(args[0])
        first["head_output"] = summary(output)
        with torch.no_grad():
            hidden = args[0] @ head.hidden.weight.T + head.hidden.bias
            direct = F.silu(hidden) @ head.output.weight.T
            if head.cell_activation == "softplus":
                direct = F.softplus(direct)
            first["direct_energy"] = direct.float().sum().item()
            first["native_energy"] = output.float().sum().item()

    def gradient_probe(v, x, cos_sin, create_graph):
        nonlocal grad_calls
        result = gradient(v, x, cos_sin, create_graph)
        if grad_calls == 0:
            first["differentiation_point"] = summary(v)
            first["puzzle_embedding"] = summary(x)
            first["gradient"] = summary(result)
        grad_calls += 1
        return result

    head.register_forward_hook(energy_probe)
    level._energy_gradient = gradient_probe
    if task == "sudoku":
        inputs = native.sudoku_inputs(cases)
    elif task == "graph":
        inputs = [[edge + 1 for edge in row] for row in native.graph_inputs(cases)]
    else:
        inputs = native.maze_inputs(cases)

    result, baseline = {}, {}
    with torch.no_grad():
        for arm in design["arms"]:
            if arm != "baseline":
                weight.copy_(original * scale_for(arm))
            case_results = []
            for index, row in enumerate(inputs[:1] if arm == "restore" else inputs):
                torch.manual_seed(config.seed)
                first = {}
                grad_calls = 0
                batch = {"inputs": torch.tensor([row], dtype=torch.int32)}
                carry = reasoner.initial_carry(batch)
                points = {}
                for step in range(1, max(design["depths"]) + 1):
                    carry, output = reasoner(carry, batch)
                    if carry.steps.item() != step:
                        raise ValueError("EBR reset before the preregistered observation")
                    if step in design["depths"]:
                        tensors = {"latent": carry.inner_carry.z, "logits": output["logits"]}
                        points[str(step)] = {**{key: summary(value) for key, value in tensors.items()},
                                             "delta": compare_at_point(tensors, baseline, (index, step), arm),
                                             "argmax": output["logits"].argmax(-1)[0].tolist(),
                                             "gradient_calls": grad_calls}
                case_results.append({"first": first, "depths": points})
            result[arm] = {"weight": summary(weight), "rows": case_results}
    return {"target": describe_weight(name, f"{wrapper}/{stored}", original), "arms": result,
            "ema_tensors_applied": applied, "cell_activation": head.cell_activation}


@torch.inference_mode()
def recursive(engine, task, cases, design):
    if engine == "trm":
        from models.recursive_reasoning.trm import TinyRecursiveReasoningModel_ACTV1 as Reasoner
    else:
        from models.hrm.hrm_act_v1 import HierarchicalReasoningModel_ACTV1 as Reasoner

    loaded = native.raw_checkpoint()
    wrapper = "state_dict/" if "state_dict" in loaded else ""
    loaded = loaded["state_dict"] if wrapper else loaded
    mapped = {key.removeprefix("_orig_mod.").removeprefix("model."): key for key in loaded}
    state = {name: loaded[key] for name, key in mapped.items()}
    model = Reasoner(native.config_recursive(state, task, max(design["depths"]))).eval()
    model.load_state_dict(state, strict=True)

    def identify(name):
        weight = model.get_parameter(name)
        if not torch.equal(weight, loaded[mapped[name]]):
            raise ValueError(f"{name} differs from checkpoint values")
        return weight, describe_weight(name, wrapper + mapped[name], loaded[mapped[name]])

    name = design["tensor"]
    weight, target = identify(name)
    original = weight.clone()
    sham_name = design.get("sham_tensor")
    sham, sham_details = identify(sham_name) if sham_name else (None, None)
    sham_original = sham.clone() if sham is not None else None
    if sham is not None and sham.shape != weight.shape:
        raise ValueError("HRM sham size mismatch")
    local = {}
    calls = {}

    def hook_for(path):
        def trace(_module, args, output):
            calls[path] = calls.get(path, 0) + 1
            if path not in local:
                local[path] = {"input": summary(args[0]), "output": summary(output)}
        return trace

    for path in [name] + ([sham_name] if sham_name else []):
        model.get_submodule(path.removesuffix(".weight")).register_forward_hook(hook_for(path))
    inputs = {"sudoku": native.sudoku_inputs, "maze_hard": native.maze_inputs,
              "pencil": lambda boards: [board["tokens"] for board in boards]}[task](cases)
    result, baseline = {}, {}
    for arm in design["arms"]:
        if arm != "baseline":
            weight.copy_(original if arm == "sham" else original * scale_for(arm))
            if sham is not None:
                sham.copy_(sham_original * (0 if arm == "sham" else 1))
        case_results = []
        for index, row in enumerate(inputs[:1] if arm == "restore" else inputs):
            local, calls = {}, {}
            batch = {"inputs": torch.tensor([row], dtype=torch.int32),
                     "puzzle_identifiers": torch.tensor([cases[index].get("puzzle_id", 0)], dtype=torch.int32)}
            carry = model.initial_carry(batch)
            points = {}
            for step in range(1, max(design["depths"]) + 1):
                carry, output = model(carry, batch)
                if carry.steps.item() != step:
                    raise ValueError("recursive model reset before the preregistered observation")
                if step in design["depths"]:
                    tensors = {"z_H": carry.inner_carry.z_H, "z_L": carry.inner_carry.z_L,
                               "logits": output["logits"]}
                    points[str(step)] = {**{key: summary(value) for key, value in tensors.items()},
                                         "delta": compare_at_point(tensors, baseline, (index, step), arm),
                                         "argmax": output["logits"].argmax(-1)[0].tolist(),
                                         "projection_calls": dict(calls)}
            case_results.append({"first": local, "depths": points})
        result[arm] = {"weight": summary(weight), "rows": case_results}
        if sham is not None:
            result[arm]["sham_weight"] = summary(sham)
    return {"target": target, "sham": sham_details, "arms": result}


def main(engine, task):
    torch.set_num_threads(1)
    torch.set_num_interop_threads(1)
    torch.manual_seed(0)
    started = perf_counter()
    design = json.loads(Path("/adapter/design.json").read_text())[f"{engine}/{task}"]
    rows = [json.loads(line) for line in sys.stdin]
    if len(rows) != design["n"] or len({row["id"] for row in rows}) != len(rows):
        raise ValueError("case denominator or unique ID mismatch")
    cases = [row["case"] for row in rows]
    if engine == "cram":
        result = cram(task, cases, design)
    elif engine == "ebr":
        result = evaluate_ebr(task, cases, design)
    else:
        result = recursive(engine, task, cases, design)
    result.update(ids=[row["id"] for row in rows], torch_version=torch.__version__,
                  elapsed_seconds=perf_counter() - started)
    print(json.dumps(result, allow_nan=False, separators=(",", ":")))


if __name__ == "__main__":
    main(*sys.argv[1:])
